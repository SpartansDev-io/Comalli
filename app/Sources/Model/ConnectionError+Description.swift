import Foundation

extension ConnectionError: LocalizedError {
    public var errorDescription: String? {
        switch self {
        case .Timeout(let seconds):
            "El servidor no respondió en \(seconds) segundos."
        case .Tunnel(let detail):
            "No se pudo abrir el túnel SSH. \(detail)"
        case .TransactionLost:
            "La transacción ya se había deshecho, así que no se guardó nada."
        case .File(let detail):
            "No se pudo escribir el archivo. \(detail)"
        case .RowChanged:
            "La fila cambió desde que se mostró. Ejecuta la consulta de nuevo."
        case .Cancelled:
            "Consulta cancelada."
        case .ReadOnly:
            "Esta conexión es de solo lectura. Puedes cambiarlo al editarla."
        case .NotConnected:
            "La conexión ya no está activa."
        case .Authentication(let detail):
            "El servidor rechazó las credenciales. \(detail)"
        case .Unreachable(let detail) where detail.contains("invalid peer certificate"):
            """
            El certificado TLS del servidor no es de confianza o no corresponde a su dirección. \
            Si usa una autoridad propia, elige su archivo PEM en la conexión. (\(detail))
            """
        case .Unreachable(let detail):
            "No se pudo llegar al servidor: \(detail)."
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
