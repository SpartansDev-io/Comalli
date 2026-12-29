import SwiftUI

/// Crear o renombrar un proyecto. Existe una sola vez para que el nombre se
/// revise igual desde cualquier lugar.
enum ProjectAction: Identifiable {
    case create
    case rename(String)

    var id: String {
        switch self {
        case .create: ""
        case .rename(let project): project
        }
    }
}

struct ProjectNameSheet: View {
    @Environment(ConnectionLibrary.self) private var library
    @Environment(\.dismiss) private var dismiss
    let action: ProjectAction
    var finished: (String) -> Void = { _ in }
    @State private var name: String
    @State private var errorMessage: String?

    init(action: ProjectAction, finished: @escaping (String) -> Void = { _ in }) {
        self.action = action
        self.finished = finished
        _name = State(initialValue: action.id)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(title).font(.headline)
            TextField("Nombre", text: $name, prompt: Text("Tienda en línea"))
                .textFieldStyle(.roundedBorder)
            if let errorMessage {
                Text(errorMessage).foregroundStyle(.red)
            }
            HStack {
                Spacer()
                Button("Cancelar", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Guardar") {
                    Task { await submit() }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(name.trimmed.isEmpty)
            }
        }
        .padding()
        .frame(width: 340)
        .onChange(of: name) { errorMessage = nil }
    }

    private var title: String {
        switch action {
        case .create: "Nuevo proyecto"
        case .rename: "Renombrar proyecto"
        }
    }

    private func submit() async {
        do {
            switch action {
            case .create:
                finished(try await library.createProject(named: name))
            case .rename(let project):
                try await library.renameProject(project, to: name)
                finished(name.trimmed)
            }
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

/// Lista de proyectos, para no escribir su nombre en cada conexión.
struct ProjectPicker: View {
    @Environment(ConnectionLibrary.self) private var library
    @Binding var project: String
    @State private var action: ProjectAction?

    var body: some View {
        LabeledContent("Proyecto") {
            HStack {
                Picker("Proyecto", selection: selection) {
                    Text("Sin proyecto").tag("")
                    if !library.projects.isEmpty {
                        Divider()
                        ForEach(library.projects, id: \.self) { Text($0).tag($0) }
                    }
                }
                .labelsHidden()
                Button("Nuevo proyecto…", systemImage: "folder.badge.plus") { action = .create }
                    .labelStyle(.iconOnly)
                    .help("Nuevo proyecto")
            }
        }
        .sheet(item: $action) { action in
            ProjectNameSheet(action: action) { project = $0 }
        }
    }

    /// Las versiones anteriores permitían espacios sobrantes en el nombre.
    private var selection: Binding<String> {
        Binding(get: { project.trimmed }, set: { project = $0 })
    }
}
