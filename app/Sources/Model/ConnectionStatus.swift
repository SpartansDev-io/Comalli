enum ConnectionStatus: Equatable, Sendable {
    case inactive
    case connecting
    case connected(ServerInfo)
    case failed(String)

    var label: String {
        switch self {
        case .inactive: "Inactiva"
        case .connecting: "Conectando"
        case .connected: "Conectada"
        case .failed: "Error"
        }
    }

    var isConnected: Bool {
        if case .connected = self { true } else { false }
    }
}
