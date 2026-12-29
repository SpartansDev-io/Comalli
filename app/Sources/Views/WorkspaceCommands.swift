import SwiftUI

/// Menús con los atajos de la conexión que se ve.
struct WorkspaceCommands: Commands {
    let library: ConnectionLibrary
    @Environment(\.openWindow) private var openWindow

    private var workspace: Workspace? { library.visibleWorkspace }

    var body: some Commands {
        CommandMenu("Consulta") {
            Button("Ejecutar todo") { withTab { await $0.runAll() } }
                .keyboardShortcut(.return, modifiers: [.command, .shift])
            Button("Ver plan") { withTab { try await $0.explain() } }
                .keyboardShortcut("e", modifiers: [.command, .shift])
                .disabled(workspace?.profile.engine.dialect == nil)
            Divider()
            Button("Dar formato") { send(#selector(FocusReportingTextView.formatText)) }
                .keyboardShortcut("f", modifiers: [.command, .shift])
            Button("Comentar líneas") { send(#selector(FocusReportingTextView.toggleLineComment)) }
                .keyboardShortcut("/")
        }
        CommandMenu("Filas") {
            Button("Recargar") { withTab { await $0.refresh() } }
                .keyboardShortcut("r")
            Button("Filtrar") { withTab { $0.isFiltering = !$0.filterableColumns.isEmpty } }
                .keyboardShortcut("l", modifiers: [.command, .shift])
            Divider()
            Button("Agregar fila…") { withTab { try await $0.startInserting() } }
                .keyboardShortcut("i")
            Button("Duplicar fila…") { withTab(duplicateSelectedRow) }
                .keyboardShortcut("d", modifiers: [.command, .shift])
            Button("Borrar filas elegidas") { withTab { try await $0.toggleDeletion(of: $0.selectedRows) } }
        }
        CommandMenu("Servidor") {
            Button(workspace?.profile.engine.reloadLabel ?? "Recargar bases") {
                Task { await workspace?.reloadSchema() }
            }
            .keyboardShortcut("r", modifiers: [.command, .shift])
            .disabled(workspace == nil)
            Button("Vaciar base de Redis…") { workspace?.sheet = .purge(.database) }
                .disabled(workspace?.allowsPurge != true)
        }
        CommandMenu("Pestañas") {
            Button("Anterior") { workspace?.selectTab(offset: -1) }
                .keyboardShortcut("[", modifiers: [.command, .shift])
            Button("Siguiente") { workspace?.selectTab(offset: 1) }
                .keyboardShortcut("]", modifiers: [.command, .shift])
            Button("Reabrir la última cerrada") { workspace?.reopenTab() }
                .keyboardShortcut("t", modifiers: [.command, .shift])
                .disabled(workspace?.closedTabs.isEmpty != false)
            Divider()
            ForEach(1..<10) { number in
                Button("Pestaña \(number)") { workspace?.selectTab(at: number - 1) }
                    .keyboardShortcut(KeyEquivalent(Character(String(number))))
            }
        }
        CommandGroup(replacing: .help) {
            Button("Atajos de teclado") { openWindow(id: ShortcutsView.windowID) }
        }
    }

    private func duplicateSelectedRow(in tab: QueryTab) async throws {
        guard let row = tab.selectedRows.first, tab.selectedRows.count == 1 else {
            throw ConnectionFailure(reason: "Elige una sola fila para duplicarla.")
        }
        try await tab.startDuplicating(row: row)
    }

    private func withTab(_ operation: @escaping @MainActor (QueryTab) async throws -> Void) {
        guard let tab = workspace?.selectedTab else { return }
        Task { await library.reportingErrors { try await operation(tab) } }
    }

    /// Lo recibe el editor que tenga el teclado.
    private func send(_ action: Selector) {
        NSApp.sendAction(action, to: nil, from: nil)
    }
}
