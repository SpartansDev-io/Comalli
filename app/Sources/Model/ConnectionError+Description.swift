import Foundation

extension ConnectionError: LocalizedError {
    public var errorDescription: String? {
        switch self {
        case .Timeout(let seconds):
            "El servidor no respondió en \(seconds) segundos."
        case .Cancelled:
            "Consulta cancelada."
        case .ReadOnly:
            "Esta conexión es de solo lectura. Puedes cambiarlo al editarla."
        case .NotConnected:
            "La conexión ya no está activa."
        case .Authentication(let detail):
            "El servidor rechazó las credenciales. \(detail)"
        case .Unreachable(let detail):
            "No se pudo llegar al servidor. \(detail)"
        case .InvalidConfig(let detail):
            "La configuración no es válida: \(detail)"
        case .InvalidQuery(let detail):
            "La consulta no es válida: \(detail)"
        case .Server(let detail):
            "El servidor devolvió un error. \(detail)"
        }
    }

    var meansConnectionLost: Bool {
        switch self {
        case .NotConnected, .Unreachable: true
        default: false
        }
    }
}
