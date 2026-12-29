import SwiftUI

struct ConnectionTree: View {
    @Environment(ConnectionLibrary.self) private var library
    @Binding var selection: UUID?
    let edit: (ConnectionProfile) -> Void
    let delete: (ConnectionProfile) -> Void

    var body: some View {
        List(selection: $selection) {
            ForEach(library.groups) { group in
                ProjectBranch(group: group, edit: edit, delete: delete)
            }
        }
        .listStyle(.sidebar)
        .overlay {
            if library.isLoaded && library.profiles.isEmpty {
                ContentUnavailableView("Sin conexiones", systemImage: "tray")
            }
        }
    }
}

private struct ProjectBranch: View {
    let group: ConnectionLibrary.ProjectGroup
    let edit: (ConnectionProfile) -> Void
    let delete: (ConnectionProfile) -> Void
    @State private var isExpanded = true

    var body: some View {
        DisclosureGroup(isExpanded: $isExpanded) {
            ForEach(group.profiles) { profile in
                ConnectionRow(profile: profile, edit: edit, delete: delete)
                    .tag(profile.id)
            }
        } label: {
            Label(group.name.nilIfEmpty ?? "Sin proyecto", systemImage: "folder")
        }
    }
}

private struct ConnectionRow: View {
    @Environment(ConnectionLibrary.self) private var library
    let profile: ConnectionProfile
    let edit: (ConnectionProfile) -> Void
    let delete: (ConnectionProfile) -> Void

    var body: some View {
        let status = library.status(of: profile.id)
        HStack {
            Label(profile.name, systemImage: profile.engine.symbolName)
                .lineLimit(1)
            Spacer()
            StatusIndicator(status: status)
        }
        .contextMenu {
            ConnectionToggle(profile: profile)
            Button("Editar…") { edit(profile) }
                .disabled(status == .connecting)
            Divider()
            Button("Borrar…", role: .destructive) { delete(profile) }
                .disabled(status == .connecting)
        }
    }
}
