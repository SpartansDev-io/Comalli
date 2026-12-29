import Foundation
import Observation

/// Consulta en curso de una conexión. Conserva solo la página visible; volver
/// atrás la pide de nuevo con el cursor guardado.
@MainActor
@Observable
final class QueryWorkspace {
    var text: String
    var target: String?
    private(set) var targets: [String] = []
    private(set) var page: QueryPage?
    /// Cambia con cada página, para que la tabla sepa cuándo recargar.
    private(set) var revision = 0
    private(set) var elapsed = Duration.zero
    private(set) var isRunning = false
    private(set) var errorMessage: String?

    private var executed = QueryRequest(text: "", target: nil, cursor: nil)
    private var cursors: [String?] = [nil]
    private let profile: ConnectionProfile
    private weak var library: ConnectionLibrary?

    init(profile: ConnectionProfile, library: ConnectionLibrary) {
        self.profile = profile
        self.library = library
        text = profile.engine.initialQuery
    }

    var pageNumber: Int { cursors.count }
    var hasPreviousPage: Bool { cursors.count > 1 }
    var hasNextPage: Bool { page?.nextCursor != nil }

    func loadTargets() async {
        guard let library else { return }
        do {
            targets = try await library.targets(of: profile)
            if target.map(targets.contains) != true {
                target = defaultTarget
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func run() async {
        if targets.isEmpty && profile.engine != .redis {
            await loadTargets()
        }
        executed = QueryRequest(text: text, target: target, cursor: nil)
        await show(cursors: [nil])
    }

    func showNextPage() async {
        guard let next = page?.nextCursor else { return }
        await show(cursors: cursors + [next])
    }

    func showPreviousPage() async {
        guard hasPreviousPage else { return }
        await show(cursors: cursors.dropLast())
    }

    private var defaultTarget: String? {
        targets.first { $0 == profile.database }
            ?? targets.first { !profile.engine.isSystemTarget($0) }
            ?? targets.first
    }

    private func show(cursors requested: [String?]) async {
        guard let library, !isRunning else { return }
        isRunning = true
        defer { isRunning = false }
        let request = QueryRequest(
            text: executed.text,
            target: executed.target,
            cursor: requested.last ?? nil
        )
        let start = ContinuousClock.now
        do {
            page = try await library.query(request, on: profile)
            cursors = requested
            errorMessage = nil
            revision += 1
        } catch {
            page = nil
            cursors = [nil]
            errorMessage = error.localizedDescription
        }
        elapsed = start.duration(to: .now)
    }
}
