import SwiftUI

/// Código guardado en una base, por clase.
struct ObjectList: View {
    let workspace: Workspace
    let database: String

    var body: some View {
        if let objects = workspace.objects[database] {
            if objects.isEmpty {
                Text("Ninguno").foregroundStyle(.secondary)
            }
            ForEach(ObjectKind.all.filter { kind in objects.contains { $0.kind == kind } }, id: \.self) { kind in
                DisclosureGroup(kind.pluralName) {
                    ForEach(objects.filter { $0.kind == kind }, id: \.self, content: row)
                }
            }
        } else {
            LoadingRow(errorMessage: workspace.objectErrors[database]) {
                await workspace.loadObjects(of: database)
            }
        }
    }

    private func row(for object: DatabaseObject) -> some View {
        Label {
            HStack {
                Text(object.displayName)
                if let table = object.table {
                    Text("en \(table)").foregroundStyle(.secondary)
                }
            }
            .lineLimit(1)
        } icon: {
            Image(systemName: object.kind.symbolName)
        }
        .help("\(object.displayName): doble clic para ver su código")
        .tag(SidebarItem.object(workspace.profile.id, object, database: database))
    }
}

/// Keys de Redis agrupadas por lo que va antes de los dos puntos.
struct KeyGroupList: View {
    let workspace: Workspace

    var body: some View {
        if let groups = workspace.keyGroups {
            if groups.isEmpty {
                Text("Sin grupos").foregroundStyle(.secondary)
            }
            ForEach(groups, id: \.self) { pattern in
                Label(pattern, systemImage: "folder")
                    .lineLimit(1)
                    .help("\(pattern): doble clic para ver sus keys")
                    .tag(SidebarItem.collection(workspace.profile.id, target: pattern))
            }
        } else {
            LoadingRow(errorMessage: workspace.errorMessage) { await workspace.loadTargets() }
        }
    }
}
