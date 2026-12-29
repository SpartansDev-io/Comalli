import SwiftUI

/// Árbol de bases, tablas, columnas e índices. Cada base se lee al abrirla.
struct SchemaPanel: View {
    let workspace: Workspace
    @State private var filter = ""

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                TextField("Filtrar tablas", text: $filter)
                    .textFieldStyle(.roundedBorder)
                Button("Volver a leer el esquema", systemImage: "arrow.clockwise") {
                    Task { await workspace.reloadSchema() }
                }
                .labelStyle(.iconOnly)
                .buttonStyle(.borderless)
                .help("Volver a leer el esquema")
            }
            .padding(8)
            List {
                ForEach(visibleTargets, id: \.self) { target in
                    TargetBranch(
                        workspace: workspace,
                        target: target,
                        filter: filter.trimmed,
                        startsExpanded: target == workspace.selectedTab?.target
                    )
                }
            }
            .listStyle(.sidebar)
            .overlay {
                if workspace.targets.isEmpty {
                    Text("Conecta para ver el esquema").foregroundStyle(.secondary)
                }
            }
        }
    }

    /// En MongoDB cada destino es una colección, así que el filtro va aquí.
    private var visibleTargets: [String] {
        let filter = filter.trimmed
        guard workspace.profile.engine == .mongodb, !filter.isEmpty else { return workspace.targets }
        return workspace.targets.filter { $0.localizedCaseInsensitiveContains(filter) }
    }
}

private struct TargetBranch: View {
    let workspace: Workspace
    let target: String
    let filter: String
    @State private var isExpanded: Bool

    init(workspace: Workspace, target: String, filter: String, startsExpanded: Bool) {
        self.workspace = workspace
        self.target = target
        self.filter = filter
        _isExpanded = State(initialValue: startsExpanded)
    }

    var body: some View {
        DisclosureGroup(isExpanded: $isExpanded) {
            if let tables = workspace.schemas[target] {
                content(tables)
            } else {
                ProgressView().controlSize(.small)
                    .task { await workspace.loadSchema(of: target) }
            }
        } label: {
            if isCollection {
                TableButton(workspace: workspace, title: target, table: target, target: target)
            } else {
                Label(target, systemImage: "cylinder")
            }
        }
    }

    /// En MongoDB cada destino ya es una colección.
    private var isCollection: Bool { workspace.profile.engine == .mongodb }

    @ViewBuilder
    private func content(_ tables: [TableInfo]) -> some View {
        if isCollection {
            ForEach(tables, id: \.name) { TableDetails(table: $0) }
        } else {
            ForEach(visible(tables), id: \.name) { table in
                DisclosureGroup {
                    TableDetails(table: table)
                } label: {
                    TableButton(
                        workspace: workspace,
                        title: table.name,
                        table: table.name,
                        target: target
                    )
                }
            }
        }
    }

    private func visible(_ tables: [TableInfo]) -> [TableInfo] {
        filter.isEmpty ? tables : tables.filter { $0.name.localizedCaseInsensitiveContains(filter) }
    }
}

private struct TableButton: View {
    let workspace: Workspace
    let title: String
    let table: String
    let target: String

    var body: some View {
        Button {
            Task { await workspace.browse(table, in: target) }
        } label: {
            Label(title, systemImage: "tablecells").lineLimit(1)
        }
        .buttonStyle(.plain)
        .help("Ver las filas de \(title)")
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
