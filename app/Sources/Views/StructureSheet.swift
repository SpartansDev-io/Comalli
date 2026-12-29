import SwiftUI

/// Columnas, índices y llaves foráneas de una tabla. Muestra el SQL antes de
/// aplicarlo.
struct StructureSheet: View {
    private enum Section: String, CaseIterable, Identifiable {
        case columns = "Columnas"
        case indexes = "Índices"
        case keys = "Llaves foráneas"
        case definition = "SQL"
        var id: Self { self }
    }

    @Environment(\.dismiss) private var dismiss
    let workspace: Workspace
    @State var path: TablePath
    @State private var draft: StructureDraft?
    @State private var definition: String?
    @State private var section = Section.columns
    @State private var isBusy = false
    @State private var errorMessage: String?
    @State private var asksToLoseData = false
    @State private var asksToDiscard = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            Divider()
            if draft != nil {
                content.disabled(isBusy || workspace.profile.isReadOnly)
            } else {
                Group {
                    if errorMessage == nil {
                        ProgressView()
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            preview
            Divider()
            actions
        }
        .frame(minWidth: 860, minHeight: 560)
        .task { await load() }
        .interactiveDismissDisabled(!changes.isEmpty || isBusy)
        .confirmationDialog("Se borrarán columnas con sus datos. No se puede deshacer.", isPresented: $asksToLoseData) {
            Button("Borrar y aplicar", role: .destructive, action: apply)
        }
        .confirmationDialog("¿Descartar los cambios?", isPresented: $asksToDiscard) {
            Button("Descartar", role: .destructive) { dismiss() }
        }
    }

    private var isSQL: Bool { workspace.profile.engine.dialect != nil }

    private var changes: [TableChange] { draft?.changes ?? [] }

    private var sections: [Section] {
        guard isSQL else { return [.indexes] }
        return Section.allCases.filter { $0 != .definition || definition != nil }
    }

    private var header: some View {
        HStack {
            if isSQL, let name = Binding($draft)?.name {
                TextField("Nombre", text: name)
                    .font(.headline)
                    .frame(maxWidth: 280)
                    .disabled(workspace.profile.isReadOnly)
            } else {
                Text(path.name).font(.headline)
            }
            Text(path.schema.map { "\(path.database).\($0)" } ?? path.database).foregroundStyle(.secondary)
            Spacer()
            if sections.count > 1 {
                Picker("Sección", selection: $section) {
                    ForEach(sections) { Text($0.rawValue).tag($0) }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .fixedSize()
            }
        }
        .padding()
    }

    @ViewBuilder private var content: some View {
        if let draft = Binding($draft) {
            switch section {
            case .columns: ColumnTable(columns: draft.columns)
            case .indexes: IndexTable(indexes: draft.indexes)
            case .keys: KeyTable(keys: draft.keys)
            case .definition: CodeEditor(text: .constant(definition ?? ""), isEditable: false, syntax: .sql(.mySql))
            }
        }
    }

    @ViewBuilder private var preview: some View {
        if !changes.isEmpty {
            Divider()
            ScrollView {
                Text(workspace.statements(for: changes, on: path).joined(separator: ";\n"))
                    .font(.system(.callout, design: .monospaced))
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(10)
            }
            .frame(height: 110)
            .background(.yellow.opacity(0.1))
        }
        if let errorMessage {
            Label(errorMessage, systemImage: "exclamationmark.triangle")
                .foregroundStyle(.red)
                .textSelection(.enabled)
                .padding([.horizontal, .top])
        }
    }

    private var actions: some View {
        HStack {
            if workspace.profile.isReadOnly {
                Label("Esta conexión es de solo lectura.", systemImage: "lock").foregroundStyle(.secondary)
            }
            Spacer()
            if isBusy {
                ProgressView().controlSize(.small)
            }
            Button("Cerrar") {
                if changes.isEmpty {
                    dismiss()
                } else {
                    asksToDiscard = true
                }
            }
            .keyboardShortcut(.cancelAction)
            if !workspace.profile.isReadOnly {
                Button("Aplicar") {
                    if draft?.losesData == true {
                        asksToLoseData = true
                    } else {
                        apply()
                    }
                }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut("s")
                .disabled(changes.isEmpty || draft?.isIncomplete == true)
                .help("Aplicar los cambios (⌘S)")
            }
        }
        .disabled(isBusy)
        .padding()
    }

    private func load() async {
        do {
            let structure = try await workspace.structure(of: path)
            draft = StructureDraft(structure, of: path)
            definition = structure.definition
            if !isSQL {
                section = .indexes
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func apply() {
        guard let draft else { return }
        isBusy = true
        errorMessage = nil
        Task {
            defer { isBusy = false }
            do {
                try await workspace.apply(draft.changes, to: path)
                path = TablePath(database: path.database, schema: path.schema, name: draft.name.trimmed)
                await load()
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }
}
