import AppKit

/// Garage lives in the menu bar. It shows a Dock icon (and a place in ⌘-Tab) only while its main
/// window is on screen, so an instance the `garage-mcp` launcher opened for an assistant, or one
/// whose window was closed, stays out of the way: no icon appears, nothing takes focus, and the menu
/// bar item is the way back in.
@MainActor
enum DockPresence {
    /// The main window's title, which every "open the window" path looks windows up by.
    static let mainWindowTitle = "Garage"

    /// `.regular` while a main window is visible, else `.accessory` (menu bar only).
    nonisolated static func policy(hasVisibleMainWindow: Bool) -> NSApplication.ActivationPolicy {
        hasVisibleMainWindow ? .regular : .accessory
    }

    static func isMainWindow(_ window: NSWindow) -> Bool {
        window.title == mainWindowTitle
    }

    /// Puts the icon in the Dock; called as a main window comes forward.
    static func showInDock() {
        apply(policy(hasVisibleMainWindow: true))
    }

    /// Takes the icon out of the Dock unless a main window other than `closing` is still visible.
    static func update(closing: NSWindow? = nil) {
        let visible = NSApp.windows.contains { isMainWindow($0) && $0 !== closing && $0.isVisible }
        apply(policy(hasVisibleMainWindow: visible))
    }

    private static func apply(_ policy: NSApplication.ActivationPolicy) {
        guard NSApp.activationPolicy() != policy else { return }
        NSApp.setActivationPolicy(policy)
    }

    /// Follows the main window from here on: the Dock icon appears as one becomes key and goes once
    /// the last one closes. Returns the observers, which the caller keeps for the life of the app.
    static func observeMainWindows() -> [NSObjectProtocol] {
        let center = NotificationCenter.default
        let becameKey = center.addObserver(forName: NSWindow.didBecomeKeyNotification, object: nil, queue: .main) { note in
            guard let window = note.object as? NSWindow else { return }
            MainActor.assumeIsolated {
                if isMainWindow(window) { showInDock() }
            }
        }
        let closing = center.addObserver(forName: NSWindow.willCloseNotification, object: nil, queue: .main) { note in
            guard let window = note.object as? NSWindow else { return }
            MainActor.assumeIsolated {
                if isMainWindow(window) { update(closing: window) }
            }
        }
        return [becameKey, closing]
    }
}
