//! Embeds `assets/icons/gmtext.ico` as integer resource ID `1` on Windows
//! so `gpui-pre-windows` (`LoadImageW(..., PCWSTR(1 as _), ...)`) displays the
//! icon in the taskbar, Alt+Tab switcher, and Explorer `.exe` properties.

fn main() {
    println!("cargo:rerun-if-changed=assets/icons/gmtext.ico");

    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        // Windows defaults to a 1 MiB main-thread stack; reserve 8 MiB to match Linux/macOS.
        match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
            Ok("msvc") => println!("cargo:rustc-link-arg-bins=/STACK:8388608"),
            Ok("gnu") => println!("cargo:rustc-link-arg-bins=-Wl,--stack,8388608"),
            _ => {}
        }

        #[cfg(windows)]
        {
            let mut res = winresource::WindowsResource::new();
            res.set_icon_with_id("assets/icons/gmtext.ico", "1");
            res.set("ProductName", "Gmtext");
            res.set(
                "FileDescription",
                "High-performance desktop text and Markdown viewer",
            );
            res.compile()
                .expect("Failed to compile Windows icon resource");
        }
    }
}
