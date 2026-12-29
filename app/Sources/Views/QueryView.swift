import SwiftUI
import UniformTypeIdentifiers

struct QueryView: View {
    let workspace: Workspace
    @Bindable var tab: QueryTab
    @Environment(ConnectionLibrary.self) private var library
    @State private var showsHistory = false
    @State private var editedCell: EditableCell?
    @State private var shownRow: RowJSON?

    var body: some View {
        VSplitView {
            VStack(spacing: 0) {
                controls
                CodeEditor(
                    text: $tab.text,
                    syntax: syntax,
                    focused: { workspace.selectedTabID = tab.id },
                    takesFocus: { workspace.takeEditorFocus(for: tab) },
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
                PageBar(tab: tab, export: export)
            }
            .frame(minHeight: 140)
            .layoutPriority(1)
        }
        .sheet(item: $editedCell) { cell in
            CellEditor(cell: cell) { try await tab.apply($0, to: cell) }
        }
        .sheet(item: $shownRow) { RowViewer(row: $0) }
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

    /// Con el panel dividido, los atajos son del lado que tiene el foco.
    private func shortcut(_ key: KeyEquivalent) -> KeyboardShortcut? {
        workspace.selectedTabID == tab.id ? KeyboardShortcut(key) : nil
    }

    private var engine: DatabaseEngine { workspace.profile.engine }

    /// Un filtro JSON se lee bien con los colores de SQL.
    private var syntax: SqlDialect? {
        engine == .mongodb ? .mySql : engine.dialect
    }

    private var controls: some View {
        HStack {
            Text(engine.queryLabel).foregroundStyle(.secondary)
            if !workspace.targets.isEmpty {
                TargetPicker(workspace: workspace, tab: tab)
            }
            Spacer()
            Button("Historial", systemImage: "clock") { showsHistory = true }
                .keyboardShortcut(shortcut("y"))
                .help("Historial y favoritas (⌘Y)")
                .popover(isPresented: $showsHistory) {
                    HistoryPanel(workspace: workspace) { showsHistory = false }
                }
            if tab.isRunning {
                ProgressView().controlSize(.small)
                Button("Cancelar", systemImage: "stop.fill") { tab.cancel() }
                    .keyboardShortcut(shortcut("."))
                    .help("Cancelar (⌘.)")
            } else {
                Button("Ejecutar", systemImage: "play.fill") {
                    Task { await tab.run() }
                }
                .keyboardShortcut(shortcut(.return))
                .help("Ejecutar la selección o la sentencia del cursor (⌘↩)")
            }
        }
        .padding(8)
    }

    private func completions(in text: String, at location: Int, isManual: Bool) -> CompletionList? {
        CompletionEngine(tables: workspace.tables(for: tab), engine: engine)
            .completions(in: text, at: location, isManual: isManual)
    }

    private func reporting(_ operation: @escaping @MainActor () async throws -> Void) {
        Task {
            do {
                try await operation()
            } catch {
                library.errorMessage = error.localizedDescription
            }
        }
    }

    private func export() {
        reporting {
            let panel = NSSavePanel()
            panel.allowedContentTypes = [.commaSeparatedText]
            panel.nameFieldStringValue = "\(workspace.profile.name).csv"
            if await panel.begin() == .OK, let file = panel.url {
                try await tab.export(to: file)
            }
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
        } else if let affectedRows = tab.page?.affectedRows, tab.page?.columns.isEmpty == true {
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
            ResultGrid(
                page: page,
                revision: tab.revision,
                position: tab.position,
                actions: ResultGrid.Actions(
                    edit: engine.dialect != nil ? { row, column in
                        reporting { editedCell = try await workspace.editableCell(in: page, row: row, column: column) }
                    } : nil,
                    showJSON: tab.canReadAgain ? { row in
                        reporting { shownRow = RowJSON(text: try await tab.rowJSON(at: row)) }
                    } : nil
                )
            )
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
    let export: () -> Void

    var body: some View {
        HStack {
            if let page = tab.page, page.affectedRows == nil {
                Text("Página \(tab.pageNumber), \(rowCount(page)), \(formattedElapsed)")
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
            }
            if let notice = tab.notice {
                Text(notice)
            }
            Spacer()
            Button("Exportar todo a CSV", systemImage: "square.and.arrow.up", action: export)
                .disabled(tab.isRunning || !tab.canReadAgain)
                .help("Exportar todo el resultado a CSV")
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
