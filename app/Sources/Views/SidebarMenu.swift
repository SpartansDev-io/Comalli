import SwiftUI

/// Clic derecho en un elemento del árbol.
struct SidebarMenu: View {
    @Environment(ConnectionLibrary.self) private var library
    @Binding var selection: SidebarItem?
    let item: SidebarItem
    let profile: ConnectionProfile
    let edit: (ConnectionProfile) -> Void
    let delete: (ConnectionProfile) -> Void

    var body: some View {
        switch item {
        case .connection:
            connectionActions
        case .database(_, let name):
            databaseActions(name)
        case .table(_, let name, _), .collection(_, let name):
            Button(profile.engine == .redis ? "Ver keys" : "Ver filas", action: open)
            if let path = workspace.path(of: item) {
                Button("Estructura…") { show(.table(path)) }
            }
            CopyNameButton(name: name)
            tableStatements
        case .object(_, let object, _):
            Button("Ver código…", action: open)
            CopyNameButton(name: object.name)
        }
    }

    private var workspace: Workspace { library.workspace(for: profile) }

    /// Lo que se abre pertenece a esta conexión, así que primero se muestra.
    private func open() {
        selection = item
        Task { await workspace.browse(item) }
    }

    private func show(_ sheet: WorkspaceSheet) {
        selection = item
        workspace.sheet = sheet
    }

    /// Solo escriben la sentencia: ejecutarla pide confirmación.
    @ViewBuilder private var tableStatements: some View {
        if !profile.isReadOnly, let dialect = profile.engine.dialect, let path = workspace.path(of: item) {
            let name = [path.schema, path.name]
                .compactMap { $0.map { SQLText.identifier($0, dialect: dialect) } }
                .joined(separator: ".")
            Divider()
            Button("Vaciar tabla…") { write("TRUNCATE TABLE \(name)", in: path.database) }
            Button("Borrar tabla…") { write("DROP TABLE \(name)", in: path.database) }
        }
    }

    private func write(_ text: String, in database: String) {
        selection = item
        workspace.openTab(text: text, target: database)
    }

    @ViewBuilder private var connectionActions: some View {
        let isConnecting = library.status(of: profile.id) == .connecting
        ConnectionToggle(profile: profile)
        Button(profile.engine == .redis ? "Actualizar grupos" : "Actualizar bases") {
            Task { await workspace.reloadSchema() }
        }
        Divider()
        Button("Editar…") { edit(profile) }
            .disabled(isConnecting)
        Button("Duplicar") {
            Task { await library.duplicate(profile) }
        }
        Divider()
        Button("Borrar…", role: .destructive) { delete(profile) }
            .disabled(isConnecting)
    }

    @ViewBuilder
    private func databaseActions(_ name: String) -> some View {
        if profile.engine.dialect != nil {
            Button("Nueva consulta") { write("", in: name) }
            if !profile.isReadOnly, let dialect = profile.engine.dialect {
                Menu("Crear") {
                    Button("Nueva tabla…") { write(SQLTemplate.table(dialect: dialect), in: name) }
                    ForEach(ObjectKind.available(in: dialect), id: \.self) { kind in
                        Button("\(kind.newTitle)…") { show(.newObject(kind, database: name)) }
                    }
                }
            }
            Button("Actualizar tablas") { workspace.forgetSchema(of: name) }
        }
        Button(workspace.pinnedDatabases.contains(name) ? "Dejar de fijar" : "Fijar arriba") {
            workspace.togglePin(of: name)
        }
        CopyNameButton(name: name)
    }
}

private struct CopyNameButton: View {
    let name: String

    var body: some View {
        Button("Copiar nombre") {
            NSPasteboard.general.replace(with: name)
        }
    }
}
