//! The window material.
//!
//! The main window is transparent and, on macOS, gets a real `NSVisualEffectView` (vibrancy) behind the web
//! content. The page paints the sidebar transparent so the material shows through, and everything else with an
//! opaque surface. Other platforms, and a macOS where the material cannot be applied, keep a fully opaque page:
//! the frontend asks [`window_vibrancy`] and only switches the transparent sidebar on when it answers `true`.

use tauri::{App, State};

/// Whether the window material is active. Managed state, read by [`window_vibrancy`].
#[derive(Debug, Clone, Copy)]
pub struct Vibrancy(pub bool);

/// Applies the window material to the main window. Never fails: `Vibrancy(false)` means "not available".
#[cfg(target_os = "macos")]
pub fn apply(app: &App) -> Vibrancy {
    use tauri::Manager;
    use window_vibrancy::{NSVisualEffectMaterial, NSVisualEffectState, apply_vibrancy};

    let Some(window) = app.get_webview_window("main") else {
        return Vibrancy(false);
    };
    // `Sidebar` is the material the system uses for sidebars; it follows the active/inactive state of the window.
    Vibrancy(
        apply_vibrancy(
            &window,
            NSVisualEffectMaterial::Sidebar,
            Some(NSVisualEffectState::FollowsWindowActiveState),
            None,
        )
        .is_ok(),
    )
}

/// No window material on this platform: the page stays opaque.
#[cfg(not(target_os = "macos"))]
pub fn apply(_app: &App) -> Vibrancy {
    Vibrancy(false)
}

/// Whether the transparent-sidebar styling can be used (the window material is behind the page).
#[tauri::command]
pub fn window_vibrancy(state: State<'_, Vibrancy>) -> bool {
    state.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vibrancy_state_is_a_plain_flag() {
        assert!(Vibrancy(true).0);
        assert!(!Vibrancy(false).0);
    }
}
