import Foundation

extension FilterOperator {
    static let all: [FilterOperator] = [.equals, .differs, .contains, .atLeast, .atMost]

    var label: String {
        switch self {
        case .equals: "es"
        case .differs: "no es"
        case .contains: "contiene"
        case .atLeast: "≥"
        case .atMost: "≤"
        }
    }
}

// MARK: - Filtrar y ordenar

extension QueryTab {
    /// Las que admiten filtro. Redis solo sabe buscar por tipo.
    var filterableColumns: [String] {
        guard hasRows, let page, let engine = workspace?.profile.engine else { return [] }
        return switch engine {
        case .redis: ["Tipo"]
        case .mongodb: page.columns
        case .mysql, .postgres: canRefineSQL ? page.columns : []
        }
    }

    var canSort: Bool {
        workspace?.profile.engine != .redis && !filterableColumns.isEmpty
    }

    private var canRefineSQL: Bool {
        guard let dialect = workspace?.profile.engine.dialect else { return false }
        return canRefineSql(text: executedText, dialect: dialect)
    }

    /// Ascendente, descendente y de vuelta al orden original.
    func toggleSort(by column: String) async {
        guard canSort else { return }
        let current = refinement.sort
        let sort: ColumnSort? = if current?.column != column {
            ColumnSort(column: column, isDescending: false)
        } else if current?.isDescending == false {
            ColumnSort(column: column, isDescending: true)
        } else {
            nil
        }
        await refine(Refinement(filters: refinement.filters, sort: sort))
    }

    func addFilter(_ filter: CellFilter) async {
        // Redis busca un solo tipo a la vez.
        let others = workspace?.profile.engine == .redis ? [] : refinement.filters.filter { $0 != filter }
        await refine(Refinement(filters: others + [filter], sort: refinement.sort))
    }

    func removeFilter(_ filter: CellFilter) async {
        let filters = refinement.filters.filter { $0 != filter }
        await refine(Refinement(filters: filters, sort: refinement.sort))
    }

    func canFilter(row: Int, column: Int) -> Bool {
        guard let page, page.rows.indices.contains(row), page.columns.indices.contains(column) else { return false }
        return filterableColumns.contains(page.columns[column])
            && (page.rows[row][column]?.count ?? 0) <= CellEditMode.maximumLength
    }

    func filter(row: Int, column: Int, excludes: Bool) async {
        guard let page, canFilter(row: row, column: column) else { return }
        await addFilter(CellFilter(
            column: page.columns[column],
            operator: excludes ? .differs : .equals,
            value: page.rows[row][column]
        ))
    }
}

// MARK: - Ir a la fila relacionada

extension QueryTab {
    /// La llave foránea de esa columna, si ya se leyó el esquema.
    func reference(ofColumn column: Int) -> ColumnReference? {
        guard let workspace, let table = page?.editable, table.columns.indices.contains(column) else { return nil }
        let name = table.columns[column].name
        return workspace.columns(of: table).first { $0.name == name }?.reference
    }

    func followReference(row: Int, column: Int) async {
        guard let workspace, let dialect = workspace.profile.engine.dialect,
              let reference = reference(ofColumn: column), let value = page?.rows[row][column]
        else { return }
        let sql = lookupSql(reference: reference, value: value, dialect: dialect)
        workspace.openTab(text: sql, target: reference.database)
        await workspace.selectedTab?.run()
    }
}

// MARK: - Plan de ejecución

extension QueryTab {
    /// Nunca ejecuta la consulta: `EXPLAIN ANALYZE` sí lo haría.
    func explain() async throws {
        guard let workspace, let dialect = workspace.profile.engine.dialect else { return }
        try await workspace.loadTargetsIfNeeded(for: self)
        let query = SQLText.executableText(in: text, selection: selection, engine: workspace.profile.engine)
        try await whileRunning {
            defer { sideQueryID = nil }
            switch dialect {
            case .postgres:
                plan = try await planText("EXPLAIN \(query)", in: workspace)
            case .mySql:
                do {
                    plan = try await planText("EXPLAIN FORMAT=TREE \(query)", in: workspace)
                } catch ConnectionError.Server {
                    // MariaDB y MySQL 5.7 no conocen ese formato.
                    plan = try await planText("EXPLAIN \(query)", in: workspace)
                }
            }
        }
    }

    private func planText(_ sql: String, in workspace: Workspace) async throws -> String {
        let request = QueryRequest(text: sql, target: target)
        sideQueryID = request.id
        let page = try await workspace.query(request)
        guard page.columns.count > 1 else {
            return page.rows.map { $0.first.flatMap(\.self) ?? "" }.joined(separator: "\n")
        }
        let steps = page.rows.map { row in
            zip(page.columns, row).map { "\($0): \($1 ?? "-")" }.joined(separator: "\n")
        }
        return steps.joined(separator: "\n\n")
    }
}
