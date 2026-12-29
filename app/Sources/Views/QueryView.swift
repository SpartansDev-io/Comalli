import SwiftUI

struct QueryView: View {
    let workspace: Workspace
    @Bindable var tab: QueryTab
    @Environment(ConnectionLibrary.self) private var library
    @State private var showsHistory = false
    @State private var editedCell: EditableCell?

    var body: some View {
        VSplitView {
            VStack(spacing: 0) {
                controls
                CodeEditor(
                    text: $tab.text,
                    highlightsSyntax: engine != .redis,
                    selectionChanged: { tab.selection = $0 },
                    completions: completions
                )
            }
            .frame(minHeight: 160)
            VStack(spacing: 0) {
                results
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .opacity(tab.isRunning ? 0.4 : 1)
                Divider()
                PageBar(tab: tab)
            }
            .frame(minHeight: 140)
            .layoutPriority(1)
        }
        .sheet(item: $editedCell) { cell in
            CellEditor(cell: cell) { try await tab.apply($0, to: cell) }
        }
        .confirmationDialog(
            "¿Ejecutar esta sentencia?",
            isPresented: $tab.unconfirmed.isPresent(),
            presenting: tab.unconfirmed
        ) { query in
            Button("Ejecutar de todos modos", role: .destructive) {
                Task { await tab.execute(query.text) }
            }
        } message: { query in
            Text("\(query.warning)\n\n\(query.text.prefix(300))")
        }
    }

    private var engine: DatabaseEngine { workspace.profile.engine }

    private var controls: some View {
        HStack {
            Text(engine.queryLabel).foregroundStyle(.secondary)
            if !workspace.targets.isEmpty {
                Picker("Consultar en", selection: $tab.target) {
                    ForEach(workspace.targets, id: \.self) { Text($0).tag(Optional($0)) }
                }
                .labelsHidden()
                .fixedSize()
            }
            Spacer()
            Button("Historial", systemImage: "clock") { showsHistory = true }
                .keyboardShortcut("y")
                .help("Historial y favoritas (⌘Y)")
                .popover(isPresented: $showsHistory) {
                    HistoryPanel(workspace: workspace) { showsHistory = false }
                }
            if tab.isRunning {
                ProgressView().controlSize(.small)
                Button("Cancelar", systemImage: "stop.fill") { tab.cancel() }
                    .keyboardShortcut(".")
                    .help("Cancelar (⌘.)")
            } else {
                Button("Ejecutar", systemImage: "play.fill") {
                    Task { await tab.run() }
                }
                .keyboardShortcut(.return)
                .help("Ejecutar la selección o la sentencia del cursor (⌘↩)")
            }
        }
        .padding(8)
    }

    private func completions(in text: String, at location: Int, isManual: Bool) -> CompletionList? {
        CompletionEngine(tables: workspace.tables(for: tab), engine: engine)
            .completions(in: text, at: location, isManual: isManual)
    }

    private func edit(_ page: QueryPage, row: Int, column: Int) async {
        do {
            editedCell = try await workspace.editableCell(in: page, row: row, column: column)
        } catch {
            library.errorMessage = error.localizedDescription
        }
    }

    private var errorMessage: String? {
        tab.errorMessage ?? (tab.page == nil ? workspace.errorMessage : nil)
    }

    @ViewBuilder private var results: some View {
        if let errorMessage {
            ContentUnavailableView {
                Label("No se pudo ejecutar", systemImage: "exclamationmark.triangle")
            } description: {
                Text(errorMessage).textSelection(.enabled)
            }
        } else if let affectedRows = tab.page?.affectedRows {
            ContentUnavailableView(
                "Listo",
                systemImage: "checkmark.circle",
                description: Text(
                    workspace.isInTransaction
                        ? "Filas afectadas: \(affectedRows). Aún no se guardan: confirma o deshaz arriba."
                        : "Filas afectadas: \(affectedRows)"
                )
            )
        } else if let page = tab.page {
            ResultGrid(page: page, revision: tab.revision, position: tab.position) { row, column in
                Task { await edit(page, row: row, column: column) }
            }
        } else {
            ContentUnavailableView(
                "Sin resultados todavía",
                systemImage: "tablecells",
                description: Text("Ejecuta la consulta con ⌘↩.")
            )
        }
    }
}

private struct PageBar: View {
    let tab: QueryTab

    var body: some View {
        HStack {
            if let page = tab.page, page.affectedRows == nil {
                Text("Página \(tab.pageNumber), \(rowCount(page)), \(formattedElapsed)")
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
            }
            Spacer()
            Button("Página anterior", systemImage: "chevron.left") {
                Task { await tab.showPreviousPage() }
            }
            .disabled(tab.isRunning || !tab.hasPreviousPage)
            Button("Página siguiente", systemImage: "chevron.right") {
                Task { await tab.showNextPage() }
            }
            .disabled(tab.isRunning || !tab.hasNextPage)
        }
        .labelStyle(.iconOnly)
        .buttonStyle(.borderless)
        .font(.callout)
        .padding(8)
    }

    private func rowCount(_ page: QueryPage) -> String {
        page.rows.count == 1 ? "1 fila" : "\(page.rows.count) filas"
    }

    private var formattedElapsed: String {
        tab.elapsed.formatted(.units(allowed: [.seconds, .milliseconds], width: .narrow))
    }
}
