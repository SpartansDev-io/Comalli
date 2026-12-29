import Foundation

extension ConnectionError: LocalizedError {
    public var errorDescription: String? {
        switch self {
        case .Timeout:
            "El servidor no respondió en 5 segundos."
        case .NotConnected:
            "La conexión ya no está activa."
        case .Authentication(let detail):
            "El servidor rechazó las credenciales. \(detail)"
        case .Unreachable(let detail):
            "No se pudo llegar al servidor. \(detail)"
        case .InvalidConfig(let detail):
            "La configuración no es válida: \(detail)"
        case .Server(let detail):
            "El servidor devolvió un error. \(detail)"
        }
    }
}
