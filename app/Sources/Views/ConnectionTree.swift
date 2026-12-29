import SwiftUI

struct ConnectionTree: View {
    @Environment(ConnectionLibrary.self) private var library
    @Binding var selection: UUID?
    let edit: (ConnectionProfile) -> Void
    let delete: (ConnectionProfile) -> Void
    @State private var search = ""

    var body: some View {
        let groups = library.groups(matching: search)
        List(selection: $selection) {
            ForEach(groups) { ProjectBranch(group: $0) }
        }
        .listStyle(.sidebar)
        .searchable(text: $search, placement: .sidebar, prompt: "Buscar conexión")
        .contextMenu(forSelectionType: UUID.self) { ids in
            if let profile = library.profile(id: ids.first) {
                menu(for: profile)
            }
        } primaryAction: { ids in
            guard let profile = library.profile(id: ids.first) else { return }
            Task { await library.connect(profile) }
        }
        .overlay {
            if library.isLoaded && library.profiles.isEmpty {
                ContentUnavailableView("Sin conexiones", systemImage: "tray")
            } else if !search.isEmpty && groups.isEmpty {
                ContentUnavailableView.search(text: search)
            }
        }
    }

    @ViewBuilder
    private func menu(for profile: ConnectionProfile) -> some View {
        let isConnecting = library.status(of: profile.id) == .connecting
        ConnectionToggle(profile: profile)
        Button("Editar…") { edit(profile) }
            .disabled(isConnecting)
        Button("Duplicar") {
            Task { await library.duplicate(profile) }
        }
        Divider()
        Button("Borrar…", role: .destructive) { delete(profile) }
            .disabled(isConnecting)
    }
}

private struct ProjectBranch: View {
    let group: ConnectionLibrary.ProjectGroup
    @State private var isExpanded = true

    var body: some View {
        DisclosureGroup(isExpanded: $isExpanded) {
            ForEach(group.profiles) { profile in
                ConnectionRow(profile: profile).tag(profile.id)
            }
        } label: {
            Label(group.name.nilIfEmpty ?? "Sin proyecto", systemImage: "folder")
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
