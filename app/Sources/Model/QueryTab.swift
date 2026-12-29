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
    private(set) var elapsed = Duration.zero
    private(set) var isRunning = false
    private(set) var errorMessage: String?

    /// En unidades UTF-16, como la entrega el editor.
    @ObservationIgnored var selection = NSRange(location: 0, length: 0)
    @ObservationIgnored private var executed = QueryRequest(id: "", text: "", target: nil, cursor: nil)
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
        if let risk = RiskyQuery(text: query, engine: workspace.profile.engine) {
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
        executed = QueryRequest(id: "", text: query, target: target, cursor: nil)
        await show(cursors: [nil])
        workspace.didExecute(query, target: target)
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

    private func show(cursors requested: [String?]) async {
        guard let workspace, !isRunning else { return }
        isRunning = true
        defer { isRunning = false }
        executed = QueryRequest(
            id: UUID().uuidString,
            text: executed.text,
            target: executed.target,
            cursor: requested.last ?? nil
        )
        let start = ContinuousClock.now
        do {
            page = try await workspace.query(executed)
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
