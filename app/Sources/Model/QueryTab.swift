import Foundation
import Observation

/// Lo que se conserva de una pestaña entre arranques: nunca sus resultados.
struct SavedTab: Codable, Equatable, Sendable {
    var id = UUID()
    var name = ""
    var text = ""
    var target: String?
}

/// Una pestaña del editor. Conserva solo la página visible; volver atrás la pide
/// de nuevo con el cursor guardado.
@MainActor
@Observable
final class QueryTab: Identifiable {
    let id: UUID
    var name: String
    var text: String
    var target: String?
    /// Consulta que espera confirmación por ser peligrosa.
    var unconfirmed: RiskyQuery?
    private(set) var page: QueryPage?
    /// Cambia con cada página, para que la tabla sepa cuándo recargar.
    private(set) var revision = 0
    /// Cambia al mostrar otras filas, pero no al recargar las mismas.
    private(set) var position = 0
    private(set) var elapsed = Duration.zero
    private(set) var isRunning = false
    private(set) var errorMessage: String?
    /// Qué hizo cada comando de MongoDB que escribe en la última ejecución.
    private(set) var summaries: [String] = []
    /// Aviso breve junto a la paginación.
    var notice: String?
    /// Filtros y orden sobre lo ejecutado. Se olvidan al ejecutar otra consulta.
    private(set) var refinement = Refinement.none
    var isFiltering = false
    var document: OpenDocument?
    /// Plan de ejecución que se está mostrando.
    var plan: String?

    /// En unidades UTF-16, como la entrega el editor.
    @ObservationIgnored var selection = NSRange(location: 0, length: 0)
    @ObservationIgnored var selectedRows = IndexSet()
    /// Consulta aparte de la que llena la tabla, para poder cancelarla.
    @ObservationIgnored var sideQueryID: String?
    @ObservationIgnored private var executed = QueryRequest(text: "", target: nil)
    private var cursors: [String?] = [nil]
    /// Pertenecen a la página visible: no se puede cambiar de página con ellas.
    var pending = PendingEdits()
    private(set) weak var workspace: Workspace?

    init(_ saved: SavedTab, workspace: Workspace) {
        id = saved.id
        name = saved.name
        text = saved.text
        target = saved.target
        self.workspace = workspace
    }

    var saved: SavedTab {
        SavedTab(id: id, name: name, text: text, target: target)
    }

    var title: String {
        let firstLine = text.trimmed.prefix { !$0.isNewline }
        let summary = firstLine.count > 24 ? firstLine.prefix(23) + "…" : firstLine
        return name.nilIfEmpty ?? String(summary).nilIfEmpty ?? "Consulta"
    }

    /// Recién abierta: sin nada escrito ni ejecutado.
    var isUntouched: Bool {
        page == nil && !isRunning
            && (text.trimmed.isEmpty || text == workspace?.profile.engine.initialQuery)
    }

    var pageNumber: Int { cursors.count }
    var hasPreviousPage: Bool { cursors.count > 1 }
    var hasNextPage: Bool { page?.nextCursor != nil }

    /// Ejecuta la selección o, sin ella, la sentencia donde está el cursor. Si es
    /// peligrosa, antes pide confirmación.
    func run() async {
        guard let engine = workspace?.profile.engine else { return }
        let query = SQLText.executableText(in: text, selection: selection, engine: engine)
        // Una selección de SQL va entera: puede ser un procedimiento con `;` dentro.
        let statements = engine == .mongodb ? SQLText.statements(in: query, engine: engine) : [query]
        await executeOnceConfirmed(statements)
        let total = SQLText.statements(in: text, engine: engine).count
        if engine == .mongodb, selection.length == 0, total > 1, !summaries.isEmpty, errorMessage == nil {
            notice = "Se ejecutó 1 de \(total) comandos. Para ejecutar todos: ⇧⌘↩"
        }
    }

    /// Ejecuta todas las sentencias en orden y se detiene en la primera que falla.
    func runAll() async {
        guard let engine = workspace?.profile.engine else { return }
        await executeOnceConfirmed(SQLText.statements(in: text, engine: engine))
    }

    private func executeOnceConfirmed(_ statements: [String]) async {
        guard let workspace, !isRunning, !isBlockedByEdits() else { return }
        let engine = workspace.profile.engine
        do {
            try SQLText.validate(statements, engine: engine)
        } catch {
            return fail(with: error)
        }
        unconfirmed = RiskyQuery(
            statements: statements,
            engine: engine,
            isInTransaction: workspace.isInTransaction
        )
        if unconfirmed == nil {
            await execute(statements)
        }
    }

    func execute(_ statements: [String]) async {
        var done: [String] = []
        for (index, statement) in statements.enumerated() {
            await execute(statement)
            guard errorMessage == nil else {
                summaries = done
                if statements.count > 1 {
                    notice = "Falló la sentencia \(index + 1) de \(statements.count); las siguientes no se ejecutaron"
                }
                return
            }
            done += [page?.summary].compactMap(\.self)
        }
        summaries = done
        if statements.count > 1 {
            notice = "Sentencias ejecutadas: \(statements.count)"
        }
    }

    func execute(_ query: String) async {
        guard let workspace, !isBlockedByEdits() else { return }
        do {
            try await workspace.loadTargetsIfNeeded(for: self)
        } catch {
            return fail(with: error)
        }
        let needsReview = SQLText.needsReview(query, engine: workspace.profile.engine)
        executed = QueryRequest(
            text: query,
            target: target,
            transaction: needsReview ? .ensure : .current
        )
        refinement = .none
        isFiltering = false
        await show(cursors: [nil])
        workspace.didExecute(query, target: target)
        if errorMessage == nil {
            await workspace.reloadDatabases(after: query)
        }
    }

    func cancel() {
        workspace?.cancelQuery(id: sideQueryID ?? executed.id)
    }

    func showNextPage() async {
        guard !isBlockedByEdits(), let next = page?.nextCursor else { return }
        await show(cursors: cursors + [next])
    }

    func showPreviousPage() async {
        guard !isBlockedByEdits(), hasPreviousPage else { return }
        await show(cursors: cursors.dropLast())
    }

    /// Muestra las mismas filas como están ahora en el servidor.
    func reload() async {
        await show(cursors: cursors, isReload: true)
    }

    /// Vuelve a leer lo que se ve, si no hay cambios que se perderían.
    func refresh() async {
        // Sin filas, lo último fue una escritura: recargar la repetiría.
        guard hasRows, !isBlockedByEdits() else { return }
        await reload()
    }

    /// Para cuando las páginas anteriores ya no existen.
    func showFirstPage() async {
        guard hasRows else { return }
        await refine(refinement)
    }

    func refine(_ refinement: Refinement) async {
        guard !isRunning, !isBlockedByEdits() else { return }
        self.refinement = refinement
        await show(cursors: [nil])
    }

    func discardPending() {
        pending = PendingEdits()
        notice = nil
    }

    func whileRunning(_ operation: () async throws -> Void) async throws {
        guard !isRunning else { return }
        isRunning = true
        notice = nil
        defer { isRunning = false }
        try await operation()
    }

    /// Mostrar otras filas perdería lo que falta guardar.
    func isBlockedByEdits() -> Bool {
        guard !pending.isEmpty else { return false }
        notice = CellEditError.pendingChanges.localizedDescription
        return true
    }

    private func show(cursors requested: [String?], isReload: Bool = false) async {
        guard let workspace, !isRunning else { return }
        isRunning = true
        notice = nil
        summaries = []
        defer { isRunning = false }
        executed = request(cursor: requested.last ?? nil)
        let start = ContinuousClock.now
        do {
            page = try await workspace.query(executed)
            pending = PendingEdits()
            selectedRows = []
            if !isReload {
                position += 1
            }
            cursors = requested
            errorMessage = nil
            revision += 1
        } catch {
            fail(with: error)
        }
        elapsed = start.duration(to: .now)
    }

    private func fail(with error: any Error) {
        page = nil
        summaries = []
        pending = PendingEdits()
        cursors = [nil]
        errorMessage = error.localizedDescription
    }
}

// MARK: - Filas

extension QueryTab {
    var hasRows: Bool { page != nil && page?.affectedRows == nil }

    /// Redis no guarda un resultado que se pueda volver a leer por posición.
    var canReadAgain: Bool {
        workspace?.profile.engine != .redis && hasRows
    }

    /// Donde se guardan los cambios: un comando de MongoDB puede leer otra colección
    /// que la elegida.
    var executedTarget: String? { page?.source ?? executed.target }
    var executedText: String { executed.text }

    func rowRequest(at index: Int, of page: QueryPage) -> RowRequest {
        RowRequest(
            query: request(cursor: executed.cursor),
            index: UInt32(index),
            columns: page.columns,
            cells: page.rows[index],
            rowId: page.rowIds.indices.contains(index) ? page.rowIds[index] : ""
        )
    }

    /// Vuelve a ejecutar la consulta para escribir todas sus filas, no solo la
    /// página visible.
    func export(to file: URL) async throws {
        guard let workspace, let page, !isRunning else { return }
        isRunning = true
        defer { isRunning = false }
        executed = request(cursor: executed.cursor)
        let summary = try await workspace.exportCSV(executed, columns: page.columns, to: file)
        notice = summary.isTruncated
            ? "Exportadas las primeras \(summary.rows) filas: hay más"
            : "Filas exportadas: \(summary.rows)"
    }

    private func request(cursor: String?) -> QueryRequest {
        QueryRequest(
            text: executed.text,
            target: executed.target,
            cursor: cursor,
            transaction: executed.transaction,
            refinement: refinement
        )
    }
}
