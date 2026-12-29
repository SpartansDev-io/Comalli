/// Lleva los avisos del núcleo, que llegan desde un hilo de Rust, a un stream
/// que la app consume en el hilo principal.
final class IdleClosureRelay: ConnectionObserver {
    let closedConnections: AsyncStream<String>
    private let continuation: AsyncStream<String>.Continuation

    init() {
        (closedConnections, continuation) = AsyncStream.makeStream()
    }

    func connectionClosedByInactivity(id: String) {
        continuation.yield(id)
    }
}
