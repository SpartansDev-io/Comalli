import SwiftUI

/// Aparece cuando hay celdas cambiadas o filas por borrar.
struct PendingBar: View {
    let tab: QueryTab
    let allowsPreview: Bool
    /// Con el panel dividido, ⌘S es del lado que tiene el foco.
    let shortcut: KeyboardShortcut?
    let report: (any Error) -> Void
    @State private var statements: String?

    var body: some View {
        HStack {
            Label(summary, systemImage: "pencil.circle.fill")
            Spacer()
            if allowsPreview {
                Button("Ver SQL") {
                    perform { statements = try await tab.pendingStatements().joined(separator: ";\n\n") }
                }
                .popover(isPresented: $statements.isPresent()) {
                    ScrollView {
                        Text(statements ?? "")
                            .font(.system(.callout, design: .monospaced))
                            .textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding()
                    }
                    .frame(width: 480, height: 220)
                }
            }
            Button("Descartar") { tab.discardPending() }
            Button("Guardar") {
                perform { try await tab.savePending() }
            }
            .buttonStyle(.borderedProminent)
            .keyboardShortcut(shortcut)
            .help("Guardar los cambios (⌘S)")
        }
        .disabled(tab.isRunning)
        .padding(8)
        .background(.yellow.opacity(0.15))
    }

    private var summary: String {
        let deleted = tab.pending.deleted.count
        let deletions = deleted == 1 ? "1 fila por borrar" : "\(deleted) filas por borrar"
        return [tab.pending.cellCount == 0 ? nil : changes, deleted == 0 ? nil : deletions]
            .compactMap(\.self)
            .joined(separator: ", ")
    }

    private var changes: String {
        let cells = tab.pending.cellCount
        let rows = tab.pending.rows.count
        return (cells == 1 ? "1 cambio" : "\(cells) cambios") + (rows == 1 ? " en 1 fila" : " en \(rows) filas")
    }

    private func perform(_ operation: @escaping @MainActor () async throws -> Void) {
        Task {
            do {
                try await operation()
            } catch {
                report(error)
            }
        }
    }
}
