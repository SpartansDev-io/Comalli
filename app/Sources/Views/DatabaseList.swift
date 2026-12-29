import SwiftUI

/// Bases de una conexión dentro del árbol. Mostrarlas la conecta.
struct DatabaseList: View {
    let workspace: Workspace
    /// Las que coinciden con la búsqueda; ninguna si no se busca o si lo que
    /// coincide es la propia conexión.
    let matches: [DatabaseNode]
    let search: String
    @Binding var expanded: Set<SidebarItem>

    var body: some View {
        if workspace.targets.isEmpty {
            LoadingRow(errorMessage: workspace.errorMessage) { await workspace.loadTargets() }
        } else {
            ForEach(matches.isEmpty ? workspace.databases : matches) { node in
                DatabaseBranch(
                    workspace: workspace,
                    node: node,
                    search: matches.isEmpty ? "" : search,
                    expanded: $expanded
                )
            }
        }
    }
}

private struct DatabaseBranch: View {
    let workspace: Workspace
    let node: DatabaseNode
    let search: String
    @Binding var expanded: Set<SidebarItem>

    var body: some View {
        let item = SidebarItem.database(workspace.profile.id, name: node.name)
        let hasMatches = !search.isEmpty && workspace.hasTable(in: node, matching: search)
        DisclosureGroup(isExpanded: $expanded.contains(item, isForced: hasMatches)) {
            if workspace.profile.engine == .mongodb {
                CollectionList(workspace: workspace, node: node, search: hasMatches ? search : "")
            } else {
                TableList(workspace: workspace, database: node.name, search: hasMatches ? search : "")
                if !hasMatches {
                    DisclosureGroup("Vistas, rutinas y triggers") {
                        ObjectList(workspace: workspace, database: node.name)
                    }
                }
            }
        } label: {
            Label(
                node.name,
                systemImage: workspace.pinnedDatabases.contains(node.name) ? "pin" : "cylinder"
            )
            .lineLimit(1)
            .help(node.name)
            .tag(item)
        }
    }
}

private struct TableList: View {
    let workspace: Workspace
    let database: String
    let search: String

    var body: some View {
        if let tables = workspace.schemas[database] {
            if tables.isEmpty {
                Text("Sin tablas").foregroundStyle(.secondary)
            }
            ForEach(tables.filter(isVisible), id: \.displayName) { table in
                DisclosureGroup {
                    TableDetails(table: table)
                } label: {
                    TableLabel(name: table.displayName).tag(
                        SidebarItem.table(
                            workspace.profile.id,
                            name: table.displayName,
                            target: database
                        )
                    )
                }
            }
        } else {
            LoadingRow(errorMessage: workspace.schemaErrors[database]) {
                await workspace.loadSchema(of: database)
            }
        }
    }

    private func isVisible(_ table: TableInfo) -> Bool {
        search.isEmpty || table.displayName.localizedCaseInsensitiveContains(search)
    }
}

private struct CollectionList: View {
    let workspace: Workspace
    let node: DatabaseNode
    let search: String

    var body: some View {
        ForEach(node.collections.filter(isVisible), id: \.self) { target in
            DisclosureGroup {
                if let tables = workspace.schemas[target] {
                    ForEach(tables, id: \.name) { TableDetails(table: $0) }
                } else {
                    LoadingRow(errorMessage: workspace.schemaErrors[target]) {
                        await workspace.loadSchema(of: target)
                    }
                }
            } label: {
                TableLabel(name: workspace.collectionName(target))
                    .tag(SidebarItem.collection(workspace.profile.id, target: target))
            }
        }
    }

    private func isVisible(_ target: String) -> Bool {
        search.isEmpty
            || workspace.collectionName(target).localizedCaseInsensitiveContains(search)
    }
}

private struct TableLabel: View {
    let name: String

    var body: some View {
        Label(name, systemImage: "tablecells")
            .lineLimit(1)
            .help("\(name): doble clic para ver sus filas")
    }
}

/// Lee lo que falta al aparecer y, si falla, ofrece repetirlo.
struct LoadingRow: View {
    let errorMessage: String?
    let load: () async -> Void

    var body: some View {
        if let errorMessage {
            VStack(alignment: .leading) {
                Text(errorMessage)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .lineLimit(nil)
                    .fixedSize(horizontal: false, vertical: true)
                Button("Reintentar") {
                    Task { await load() }
                }
                .controlSize(.small)
            }
        } else {
            ProgressView()
                .controlSize(.small)
                .task { await load() }
        }
    }
}

private struct TableDetails: View {
    let table: TableInfo

    var body: some View {
        ForEach(table.columns, id: \.name) { column in
            detail(
                column.name,
                column.isNullable ? "\(column.dataType), admite NULL" : column.dataType,
                symbol: column.isPrimaryKey ? "key.fill" : "circle.fill"
            )
        }
        ForEach(table.indexes, id: \.name) { index in
            detail(
                index.name,
                (index.isUnique ? "único: " : "índice: ") + index.columns.joined(separator: ", "),
                symbol: "list.number"
            )
        }
    }

    private func detail(_ name: String, _ description: String, symbol: String) -> some View {
        Label {
            HStack {
                Text(name)
                Text(description).foregroundStyle(.secondary)
            }
            .lineLimit(1)
        } icon: {
            Image(systemName: symbol).imageScale(.small).foregroundStyle(.secondary)
        }
        .font(.callout)
        .help(description)
    }
}
