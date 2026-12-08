//! Update check polling, background download progress, and Hot Exit safe restart.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use gmtext::updater::{
    UpdateApplyOutcome, UpdateCheckResult, UpdateInfo, UpdateUiState, check_for_update,
    download_and_apply_update, now_epoch_secs, preflight_manual_reason, should_auto_check,
};

use super::*;

impl GmtextApp {
    pub(super) fn cancel_background_update_download(&mut self) {
        if let Some(flag) = self.update_cancel.take() {
            flag.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn has_available_update(&self) -> bool {
        matches!(
            self.update_state,
            UpdateUiState::Available(_)
                | UpdateUiState::ReadyToRestart { .. }
                | UpdateUiState::ManualRequired { .. }
        )
    }

    pub(super) fn open_settings_section(
        &mut self,
        section: SettingsSection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.encoding_picker_open = false;
        self.language_picker_open = false;
        self.viewport_context_menu = None;
        self.tab_context_menu = None;
        self.settings_modal.update(cx, |sm, cx| {
            sm.open_section(section, self.config.clone(), window, cx);
        });
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn set_update_state(&mut self, state: UpdateUiState, cx: &mut Context<Self>) {
        self.update_state = state.clone();
        self.settings_modal
            .update(cx, |sm, cx| sm.set_update_state(state, cx));
        cx.notify();
    }

    fn apply_available_update(
        &mut self,
        info: UpdateInfo,
        manual_reason: Option<gmtext::updater::ManualUpdateReason>,
        cx: &mut Context<Self>,
    ) {
        if let Some(reason) = manual_reason {
            self.set_update_state(UpdateUiState::ManualRequired { info, reason }, cx);
        } else {
            self.set_update_state(UpdateUiState::Available(info), cx);
        }
    }

    pub(super) fn start_auto_update_check(&mut self, cx: &mut Context<Self>) {
        let now = now_epoch_secs();
        if !should_auto_check(
            self.config.auto_check_updates,
            self.config.last_update_check,
            now,
        ) {
            return;
        }
        let locale = self.config.locale;
        self.update_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let should_continue = this
                .read_with(cx, |app, _| {
                    app.config.auto_check_updates && matches!(app.update_state, UpdateUiState::Idle)
                })
                .unwrap_or(false);
            if !should_continue {
                return;
            }
            let res = cx
                .background_executor()
                .spawn(async move {
                    let result = check_for_update(env!("CARGO_PKG_VERSION"), locale)?;
                    let mapped = match result {
                        UpdateCheckResult::UpToDate => None,
                        UpdateCheckResult::Available(info) => {
                            let reason = preflight_manual_reason(&info);
                            Some((info, reason))
                        }
                    };
                    Ok::<_, anyhow::Error>(mapped)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.update_task = None;
                let Ok(maybe_update) = res else {
                    // Keep last_update_check untouched on network errors so next launch retries.
                    return;
                };
                this.config.last_update_check = Some(now_epoch_secs());
                this.save_config();
                if let Some((info, reason)) = maybe_update
                    && matches!(
                        this.update_state,
                        UpdateUiState::Idle | UpdateUiState::UpToDate
                    )
                {
                    let version = info.version.clone();
                    this.apply_available_update(info, reason, cx);
                    let prefix = strings(this.config.locale).about_update_toast;
                    this.set_update_toast(format!("{prefix}: {version}"), cx);
                }
            });
        }));
    }

    pub(super) fn start_manual_update_check(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.update_state,
            UpdateUiState::Checking | UpdateUiState::Downloading { .. }
        ) {
            return;
        }
        let locale = self.config.locale;
        self.set_update_state(UpdateUiState::Checking, cx);
        self.update_task = Some(cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let result = check_for_update(env!("CARGO_PKG_VERSION"), locale)?;
                    let mapped = match result {
                        UpdateCheckResult::UpToDate => None,
                        UpdateCheckResult::Available(info) => {
                            let reason = preflight_manual_reason(&info);
                            Some((info, reason))
                        }
                    };
                    Ok::<_, anyhow::Error>(mapped)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.update_task = None;
                match res {
                    Ok(None) => {
                        this.config.last_update_check = Some(now_epoch_secs());
                        this.save_config();
                        this.set_update_state(UpdateUiState::UpToDate, cx);
                    }
                    Ok(Some((info, reason))) => {
                        this.config.last_update_check = Some(now_epoch_secs());
                        this.save_config();
                        this.apply_available_update(info, reason, cx);
                    }
                    Err(err) => {
                        this.set_update_state(UpdateUiState::Failed(err.to_string()), cx);
                    }
                }
            });
        }));
    }

    pub(super) fn start_online_update(&mut self, cx: &mut Context<Self>) {
        let info = match &self.update_state {
            UpdateUiState::Available(info) => info.clone(),
            _ => return,
        };
        let total_hint = info.asset_size;
        let cancel = Arc::new(AtomicBool::new(false));
        self.update_cancel = Some(Arc::clone(&cancel));
        self.set_update_state(
            UpdateUiState::Downloading {
                info: info.clone(),
                downloaded: 0,
                total: total_hint,
            },
            cx,
        );

        let progress = Arc::new((AtomicU64::new(0), AtomicU64::new(total_hint.unwrap_or(0))));
        let result_slot: Arc<parking_lot::Mutex<Option<anyhow::Result<UpdateApplyOutcome>>>> =
            Arc::new(parking_lot::Mutex::new(None));

        let p_bg = Arc::clone(&progress);
        let r_bg = Arc::clone(&result_slot);
        let cancel_bg = Arc::clone(&cancel);
        let info_bg = info.clone();
        cx.background_executor()
            .spawn(async move {
                let outcome = download_and_apply_update(
                    &info_bg,
                    env!("CARGO_PKG_VERSION"),
                    &cancel_bg,
                    move |dl, tot| {
                        p_bg.0.store(dl, Ordering::Relaxed);
                        p_bg.1.store(tot.unwrap_or(0), Ordering::Relaxed);
                    },
                );
                *r_bg.lock() = Some(outcome);
            })
            .detach();

        self.update_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let done = result_slot.lock().take();
                if let Some(outcome) = done {
                    let _ = this.update(cx, |this, cx| {
                        this.update_task = None;
                        this.update_cancel = None;
                        match outcome {
                            Ok(UpdateApplyOutcome::ReadyToRestart { version, exe_path }) => {
                                this.set_update_state(
                                    UpdateUiState::ReadyToRestart { version, exe_path },
                                    cx,
                                );
                            }
                            Ok(UpdateApplyOutcome::ManualRequired {
                                release_url,
                                reason,
                            }) => {
                                let info_manual = UpdateInfo {
                                    release_url,
                                    ..info.clone()
                                };
                                this.set_update_state(
                                    UpdateUiState::ManualRequired {
                                        info: info_manual,
                                        reason,
                                    },
                                    cx,
                                );
                            }
                            Ok(UpdateApplyOutcome::Cancelled) => {
                                if matches!(this.update_state, UpdateUiState::Downloading { .. }) {
                                    this.set_update_state(UpdateUiState::Available(info), cx);
                                }
                            }
                            Err(err) => {
                                this.set_update_state(UpdateUiState::Failed(err.to_string()), cx);
                            }
                        }
                    });
                    break;
                }

                let downloaded = progress.0.load(Ordering::Relaxed);
                let raw_total = progress.1.load(Ordering::Relaxed);
                let total = (raw_total > 0).then_some(raw_total).or(total_hint);
                let alive = this
                    .update(cx, |this, cx| {
                        if matches!(this.update_state, UpdateUiState::Downloading { .. }) {
                            this.set_update_state(
                                UpdateUiState::Downloading {
                                    info: info.clone(),
                                    downloaded,
                                    total,
                                },
                                cx,
                            );
                        }
                    })
                    .is_ok();
                if !alive {
                    cancel.store(true, Ordering::Relaxed);
                    break;
                }
            }
        }));
    }

    pub(super) fn cancel_online_update(&mut self, cx: &mut Context<Self>) {
        self.cancel_background_update_download();
        self.update_task = None;
        if let UpdateUiState::Downloading { info, .. } = self.update_state.clone() {
            self.set_update_state(UpdateUiState::Available(info), cx);
        }
    }

    pub(super) fn restart_to_apply_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let exe_path = match &self.update_state {
            UpdateUiState::ReadyToRestart { exe_path, .. } => exe_path.clone(),
            _ => return,
        };

        if !self.config.hot_exit && self.any_dirty(cx) {
            let msg = strings(self.config.locale).about_update_dirty_blocked;
            self.set_toast(msg, true, cx);
            return;
        }

        let bounds = match window.window_bounds() {
            WindowBounds::Windowed(b)
            | WindowBounds::Maximized(b)
            | WindowBounds::Fullscreen(b) => b,
        };
        let geom = WindowGeometry {
            x: f32::from(bounds.origin.x),
            y: f32::from(bounds.origin.y),
            width: f32::from(bounds.size.width),
            height: f32::from(bounds.size.height),
            maximized: window.is_maximized(),
        };
        if self.config.hot_exit {
            self.persist_hot_exit_sync(cx);
        }
        self.persist_window_and_session(geom, cx);
        self.quitting = true;
        self.tray = None;
        self.single_instance = None;

        match std::process::Command::new(&exe_path).spawn() {
            Ok(_) => cx.quit(),
            Err(err) => {
                self.quitting = false;
                if let gmtext::single_instance::InstanceRole::Primary(srv) =
                    gmtext::single_instance::acquire_or_forward(&[])
                {
                    self.single_instance = Some(srv);
                    self.start_ipc_poller(window, cx);
                }
                let prefix = strings(self.config.locale).about_update_failed;
                self.set_toast(format!("{prefix}: {err}"), true, cx);
            }
        }
    }
}
