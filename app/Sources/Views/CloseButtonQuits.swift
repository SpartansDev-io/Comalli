import AppKit
import SwiftUI

/// Con una sola ventana, cerrarla es salir. Pedir la salida directamente deja la
/// ventana a la vista mientras la app pregunta por una transacción abierta.
struct CloseButtonQuits: NSViewRepresentable {
    func makeNSView(context: Context) -> NSView {
        AttachedView()
    }

    func updateNSView(_ view: NSView, context: Context) {}

    private final class AttachedView: NSView {
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            let button = window?.standardWindowButton(.closeButton)
            button?.target = NSApp
            button?.action = #selector(NSApplication.terminate)
        }
    }
}
