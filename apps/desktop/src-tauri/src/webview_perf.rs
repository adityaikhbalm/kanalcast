/// Windows WebView2 memory-target tuning helpers.
/// Lowers WebView2 working-set caches when the main window loses focus or minimizes,
/// while preserving timers, listeners, and local OAuth callbacks.
pub fn set_memory_target_low(window: &tauri::WebviewWindow, low: bool) {
    #[cfg(target_os = "windows")]
    {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        };
        use windows_core::Interface;

        let _ = window.with_webview(move |webview| {
            // SAFETY: COM interface calls (`CoreWebView2`, `SetMemoryUsageTargetLevel`) run on the
            // WebView2 UI thread inside Tauri's `with_webview` callback for a live controller.
            unsafe {
                if let Ok(core) = webview.controller().CoreWebView2() {
                    if let Ok(wv19) = core.cast::<ICoreWebView2_19>() {
                        let level = if low {
                            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                        } else {
                            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                        };
                        let _ = wv19.SetMemoryUsageTargetLevel(level);
                    }
                }
            }
        });
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, low);
    }
}
