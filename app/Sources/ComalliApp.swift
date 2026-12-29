import SwiftUI

@main
struct ComalliApp: App {
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate

    var body: some Scene {
        let library = delegate.library
        Window("Comalli", id: "main") {
            ContentView()
                .background(CloseButtonQuits())
                .environment(library)
                .task { await library.load() }
                .task { await library.observeIdleClosures() }
        }
        .defaultSize(width: 900, height: 560)
        // Quita «Cerrar» del menú: cerraría la ventana sin preguntar.
        .commands {
            CommandGroup(replacing: .saveItem) {}
            TextEditingCommands()
            WorkspaceCommands(library: library)
            CommandGroup(replacing: .importExport) {
                Button("Importar conexiones…") { ConnectionTransfer.importConnections(into: library) }
                Button("Exportar conexiones…") { ConnectionTransfer.exportConnections(of: library) }
            }
        }
        Window("Atajos de teclado", id: ShortcutsView.windowID) { ShortcutsView() }
            .windowResizability(.contentSize)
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
            let hasTransactions = await library.hasOpenTransactions()
            let isBlocked = hasTransactions || library.hasPendingEdits
            sender.reply(toApplicationShouldTerminate: !isBlocked || confirmsLosingChanges())
        }
        return .terminateLater
    }

    private func confirmsLosingChanges() -> Bool {
        let alert = NSAlert()
        alert.messageText = "Hay cambios sin guardar"
        alert.informativeText = "Si sales ahora, se perderán las celdas editadas y las transacciones sin confirmar."
        alert.addButton(withTitle: "Cancelar")
        alert.addButton(withTitle: "Salir sin guardar")
        return alert.runModal() == .alertSecondButtonReturn
    }
}
