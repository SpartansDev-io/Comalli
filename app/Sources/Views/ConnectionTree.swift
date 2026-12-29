import SwiftUI

/// Proyectos, conexiones, bases y tablas. Cada nivel se lee al abrirlo.
struct ConnectionTree: View {
    @Environment(ConnectionLibrary.self) private var library
    @Binding var selection: SidebarItem?
    let edit: (ConnectionProfile) -> Void
    let delete: (ConnectionProfile) -> Void
    let create: (_ project: String) -> Void
    let changeProject: (ProjectAction) -> Void
    @State private var search = ""
    @State private var expanded: Set<SidebarItem> = []

    var body: some View {
        let groups = library.groups(matching: search)
        List(selection: $selection) {
            ForEach(groups) { group in
                ProjectBranch(
                    group: group,
                    search: search.trimmed,
                    create: create,
                    changeProject: changeProject,
                    expanded: $expanded
                )
            }
        }
        .listStyle(.sidebar)
        .searchable(text: $search, placement: .sidebar, prompt: "Base, tabla…")
        .contextMenu(forSelectionType: SidebarItem.self) { items in
            if let item = items.first, let profile = library.profile(id: item.connectionID) {
                SidebarMenu(item: item, profile: profile, edit: edit, delete: delete)
            }
        } primaryAction: { items in
            items.first.map(open)
        }
        .overlay {
            if library.isLoaded && library.profiles.isEmpty && library.projects.isEmpty {
                ContentUnavailableView {
                    Label("Sin conexiones", systemImage: "tray")
                } description: {
                    Text("Crea una con ⌘N o tráelas de otra Mac.")
                } actions: {
                    Button("Importar…") { ConnectionTransfer.importConnections(into: library) }
                }
            } else if !search.isEmpty && groups.isEmpty {
                ContentUnavailableView.search(text: search)
            }
        }
    }

    /// Doble clic o Intro.
    private func open(_ item: SidebarItem) {
        guard let profile = library.profile(id: item.connectionID) else { return }
        switch item {
        case .connection:
            expanded.insert(item)
            Task { await library.connect(profile) }
        case .database:
            expanded.formSymmetricDifference([item])
        case .table, .collection:
            Task { await library.workspace(for: profile).browse(item) }
        }
    }
}

private struct SidebarMenu: View {
    @Environment(ConnectionLibrary.self) private var library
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
            Button("Ver filas") {
                Task { await workspace.browse(item) }
            }
            CopyNameButton(name: name)
        }
    }

    private var workspace: Workspace { library.workspace(for: profile) }

    @ViewBuilder private var connectionActions: some View {
        let isConnecting = library.status(of: profile.id) == .connecting
        ConnectionToggle(profile: profile)
        if profile.engine != .redis {
            Button("Actualizar bases") {
                Task { await workspace.reloadSchema() }
            }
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
            Button("Nueva consulta") { workspace.openTab(target: name) }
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
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(name, forType: .string)
        }
    }
}

private struct ProjectBranch: View {
    @Environment(ConnectionLibrary.self) private var library
    let group: ConnectionLibrary.ProjectGroup
    let search: String
    let create: (_ project: String) -> Void
    let changeProject: (ProjectAction) -> Void
    @Binding var expanded: Set<SidebarItem>
    @State private var isExpanded = true

    var body: some View {
        DisclosureGroup(isExpanded: $isExpanded) {
            ForEach(group.profiles) { profile in
                ConnectionBranch(profile: profile, search: search, expanded: $expanded)
            }
            if group.profiles.isEmpty {
                Button("Nueva conexión…", systemImage: "plus") { create(group.name) }
                    .buttonStyle(.borderless)
            }
        } label: {
            Label(group.name.nilIfEmpty ?? "Sin proyecto", systemImage: "folder")
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(.rect)
                .contextMenu { menu }
        }
    }

    @ViewBuilder private var menu: some View {
        Button("Nueva conexión aquí…") { create(group.name) }
        if !group.name.isEmpty {
            Button("Renombrar proyecto…") { changeProject(.rename(group.name)) }
            // Con una búsqueda activa, el grupo puede no mostrar todas.
            if group.profiles.isEmpty {
                Button("Borrar proyecto") {
                    Task { await library.removeEmptyProject(group.name) }
                }
            }
        }
    }
}

private struct ConnectionBranch: View {
    @Environment(ConnectionLibrary.self) private var library
    let profile: ConnectionProfile
    let search: String
    @Binding var expanded: Set<SidebarItem>

    var body: some View {
        let item = SidebarItem.connection(profile.id)
        if profile.engine == .redis {
            ConnectionRow(profile: profile).tag(item)
        } else {
            let matches = search.isEmpty ? [] : library.databases(of: profile, matching: search)
            DisclosureGroup(isExpanded: $expanded.contains(item, isForced: !matches.isEmpty)) {
                DatabaseList(
                    workspace: library.workspace(for: profile),
                    matches: matches,
                    search: search,
                    expanded: $expanded
                )
            } label: {
                ConnectionRow(profile: profile).tag(item)
            }
        }
    }
}

private struct ConnectionRow: View {
    @Environment(ConnectionLibrary.self) private var library
    let profile: ConnectionProfile

    var body: some View {
        HStack {
            Label(profile.name, systemImage: profile.engine.symbolName)
                .lineLimit(1)
                .help(profile.name)
            Spacer()
            if profile.isProduction {
                Text("PROD")
                    .font(.caption2.bold())
                    .foregroundStyle(.white)
                    .padding(.horizontal, 4)
                    .background(.red, in: .rect(cornerRadius: 3))
                    .accessibilityLabel("Producción")
            }
            StatusIndicator(status: library.status(of: profile.id))
        }
    }
}
