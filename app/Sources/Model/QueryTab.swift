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
    /// Resultado de la última exportación.
    private(set) var notice: String?

    /// En unidades UTF-16, como la entrega el editor.
    @ObservationIgnored var selection = NSRange(location: 0, length: 0)
    @ObservationIgnored private var executed = QueryRequest(text: "", target: nil)
    private var cursors: [String?] = [nil]
    private weak var workspace: Workspace?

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
        guard let workspace, !isRunning else { return }
        let query = SQLText.executableText(
            in: text,
            selection: selection,
            engine: workspace.profile.engine
        )
        let risk = RiskyQuery(
            text: query,
            engine: workspace.profile.engine,
            isInTransaction: workspace.isInTransaction
        )
        if let risk {
            unconfirmed = risk
        } else {
            await execute(query)
        }
    }

    func execute(_ query: String) async {
        guard let workspace else { return }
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
        await show(cursors: [nil])
        workspace.didExecute(query, target: target)
    }

    /// Aplica el cambio de inmediato, salvo que ya hubiera una transacción abierta.
    func apply(_ newValue: String?, to cell: EditableCell) async throws {
        guard let workspace, !isRunning else { return }
        let sql = cell.sql(settingTo: newValue)
        let edit = QueryRequest(text: sql, target: target, transaction: .ensure)
        let result = try await workspace.query(edit)
        guard result.affectedRows == 1 else { throw CellEditError.rowNotUpdated }
        if result.startedTransaction {
            try await workspace.endTransaction(commit: true)
        }
        workspace.didExecute(sql, target: target)
        await show(cursors: cursors, isReload: true)
    }

    func cancel() {
        workspace?.cancelQuery(id: executed.id)
    }

    func showNextPage() async {
        guard let next = page?.nextCursor else { return }
        await show(cursors: cursors + [next])
    }

    func showPreviousPage() async {
        guard hasPreviousPage else { return }
        await show(cursors: cursors.dropLast())
    }

    private func show(cursors requested: [String?], isReload: Bool = false) async {
        guard let workspace, !isRunning else { return }
        isRunning = true
        notice = nil
        defer { isRunning = false }
        executed = request(cursor: requested.last ?? nil)
        let start = ContinuousClock.now
        do {
            page = try await workspace.query(executed)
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
        cursors = [nil]
        errorMessage = error.localizedDescription
    }
}

// MARK: - Filas

extension QueryTab {
    /// Redis no guarda un resultado que se pueda volver a leer por posición.
    var canReadAgain: Bool {
        workspace?.profile.engine != .redis && page != nil && page?.affectedRows == nil
    }

    func rowJSON(at index: Int) async throws -> String {
        guard let workspace, let page else { throw ConnectionError.NotConnected }
        return try await workspace.fullRow(
            RowRequest(
                query: request(cursor: executed.cursor),
                index: UInt32(index),
                columns: page.columns,
                cells: page.rows[index]
            )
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
            transaction: executed.transaction
        )
    }
}
