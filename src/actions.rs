//! Global GPUI actions and keyboard shortcut bindings for Gmtext.

use gpui::{App, KeyBinding, actions};

actions!(
    gmtext,
    [
        OpenFile,
        OpenFolder,
        CloseTab,
        NextTab,
        PrevTab,
        ToggleSearch,
        CloseOverlay,
        NextMatch,
        PrevMatch,
        OpenGotoLine,
        ToggleSidebar,
        ModeSource,
        ModePreview,
        ModeSplit,
        ToggleWordWrap,
        ToggleLineNumbers,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        CopySelection,
        SelectAll,
        CycleTheme,
        CycleLocale,
        ReloadFile,
        OpenSettings,
    ]
);

/// Registers application-wide keyboard shortcuts.
pub fn register_keybindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-o", OpenFile, None),
        KeyBinding::new("ctrl-shift-o", OpenFolder, None),
        KeyBinding::new("ctrl-,", OpenSettings, None),
        KeyBinding::new("ctrl-w", CloseTab, None),
        KeyBinding::new("ctrl-tab", NextTab, None),
        KeyBinding::new("ctrl-shift-tab", PrevTab, None),
        KeyBinding::new("ctrl-f", ToggleSearch, None),
        KeyBinding::new("escape", CloseOverlay, None),
        KeyBinding::new("f3", NextMatch, None),
        KeyBinding::new("shift-f3", PrevMatch, None),
        KeyBinding::new("ctrl-g", OpenGotoLine, None),
        KeyBinding::new("ctrl-b", ToggleSidebar, None),
        KeyBinding::new("ctrl-1", ModeSource, None),
        KeyBinding::new("ctrl-2", ModePreview, None),
        KeyBinding::new("ctrl-3", ModeSplit, None),
        KeyBinding::new("alt-z", ToggleWordWrap, None),
        KeyBinding::new("ctrl-=", ZoomIn, None),
        KeyBinding::new("ctrl-+", ZoomIn, None),
        KeyBinding::new("ctrl--", ZoomOut, None),
        KeyBinding::new("ctrl-0", ZoomReset, None),
        KeyBinding::new("ctrl-c", CopySelection, None),
        KeyBinding::new("ctrl-a", SelectAll, None),
        KeyBinding::new("f5", ReloadFile, None),
    ]);
}
