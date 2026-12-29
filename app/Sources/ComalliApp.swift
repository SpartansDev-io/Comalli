import SwiftUI

@main
struct ComalliApp: App {
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate

    var body: some Scene {
        let library = delegate.library
        Window("Comalli", id: "main") {
            ContentView()
                .environment(library)
                .task { await library.load() }
                .task { await library.observeIdleClosures() }
        }
        .defaultSize(width: 900, height: 560)
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    let library = ConnectionLibrary.live()

    /// Las pestañas se guardan tras una pausa; salir antes perdería lo último.
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        Task {
            await library.saveWorkspaces()
            await library.saveHistory()
            let isBlocked = await library.hasOpenTransactions()
            let exits = !isBlocked || confirmsLosingChanges()
            sender.reply(toApplicationShouldTerminate: exits)
            if !exits {
                // Si se salía por cerrar la ventana, ya no está a la vista.
                sender.windows.first(where: \.canBecomeMain)?.makeKeyAndOrderFront(nil)
            }
        }
        return .terminateLater
    }

    private func confirmsLosingChanges() -> Bool {
        let alert = NSAlert()
        alert.messageText = "Hay una transacción sin confirmar"
        alert.informativeText = "Si sales ahora, el servidor deshará sus cambios."
        alert.addButton(withTitle: "Cancelar")
        alert.addButton(withTitle: "Salir y deshacer")
        return alert.runModal() == .alertSecondButtonReturn
    }
}
