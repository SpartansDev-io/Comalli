import SwiftUI

/// Código de una vista, un procedimiento, una función, un trigger o un evento.
struct ObjectEditor: View {
    @Environment(\.dismiss) private var dismiss
    let workspace: Workspace
    /// Nada si se está creando.
    let object: DatabaseObject?
    let kind: ObjectKind
    let database: String
    @State private var original = ""
    @State private var text = ""
    @State private var isBusy = true
    @State private var errorMessage: String?
    @State private var confirmation: Confirmation?

    private enum Confirmation: String {
        case drop = "¿Borrarlo de la base? No se puede deshacer."
        case discard = "¿Descartar los cambios?"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Label(object?.displayName ?? kind.newTitle, systemImage: kind.symbolName)
                .font(.headline)
                .padding()
            CodeEditor(
                text: $text,
                isEditable: !isBusy && !workspace.profile.isReadOnly,
                syntax: workspace.profile.engine.dialect.map(CodeSyntax.sql)
            )
            Divider()
            if let errorMessage {
                Label(errorMessage, systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
                    .textSelection(.enabled)
                    .padding([.horizontal, .top])
            } else if let caution {
                Label(caution, systemImage: "info.circle")
                    .foregroundStyle(.secondary)
                    .padding([.horizontal, .top])
            }
            actions
        }
        .frame(minWidth: 720, minHeight: 540)
        .task { await load() }
        .interactiveDismissDisabled(isChanged || isBusy)
        .confirmationDialog(confirmation?.rawValue ?? "", isPresented: $confirmation.isPresent()) {
            if confirmation == .drop {
                Button("Borrar", role: .destructive) { perform(drop) }
            } else {
                Button("Descartar", role: .destructive) { dismiss() }
            }
        }
    }

    private var actions: some View {
        HStack {
            Button("Copiar") { NSPasteboard.general.replace(with: text) }
            if object != nil && !workspace.profile.isReadOnly {
                Button("Borrar…", role: .destructive) { confirmation = .drop }
            }
            Spacer()
            if isBusy {
                ProgressView().controlSize(.small)
            }
            Button("Cerrar") {
                if isChanged {
                    confirmation = .discard
                } else {
                    dismiss()
                }
            }
            .keyboardShortcut(.cancelAction)
            if !workspace.profile.isReadOnly {
                Button(object == nil ? "Crear" : "Guardar") { perform(save) }
                    .keyboardShortcut("s")
                    .disabled(text.trimmed.isEmpty || (object != nil && !isChanged))
                    .help("Guardar en la base (⌘S)")
            }
        }
        .disabled(isBusy)
        .padding()
    }

    private var isChanged: Bool { text != original }

    private var caution: String? {
        guard !workspace.profile.isReadOnly else { return CellEditError.readOnly.localizedDescription }
        guard object != nil, workspace.profile.engine == .mysql else { return nil }
        return "MySQL lo borra y lo vuelve a crear. Si el código nuevo falla se restaura el anterior, "
            + "pero los permisos dados a otros usuarios sobre él pueden perderse."
    }

    private func load() async {
        defer { isBusy = false }
        do {
            if let object {
                original = try await workspace.definition(of: object, in: database)
            } else if let dialect = workspace.profile.engine.dialect {
                original = SQLTemplate.object(kind, dialect: dialect)
            }
            text = original
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func save() async throws {
        if let object {
            try await workspace.replace(object, original: original, with: text.trimmed, in: database)
        } else {
            try await workspace.create(text.trimmed, in: database)
        }
    }

    private func drop() async throws {
        guard let object else { return }
        try await workspace.drop(object, in: database)
    }

    /// Solo cierra si el servidor aceptó el cambio.
    private func perform(_ operation: @escaping @MainActor () async throws -> Void) {
        isBusy = true
        errorMessage = nil
        Task {
            defer { isBusy = false }
            do {
                try await operation()
                dismiss()
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }
}
