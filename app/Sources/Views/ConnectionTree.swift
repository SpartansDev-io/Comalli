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
                SidebarMenu(selection: $selection, item: item, profile: profile, edit: edit, delete: delete)
            }
        } primaryAction: { items in
            items.first.map(open)
        }
        .safeAreaInset(edge: .bottom, spacing: 0) { VersionLabel() }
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
        case .table, .collection, .object:
            Task { await library.workspace(for: profile).browse(item) }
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
            DisclosureGroup(isExpanded: $expanded.contains(item, isForced: false)) {
                KeyGroupList(workspace: library.workspace(for: profile))
            } label: {
                ConnectionRow(profile: profile).tag(item)
            }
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
