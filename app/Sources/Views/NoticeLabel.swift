import SwiftUI

/// Un aviso con el color solo en el ícono: el verde y el naranja del sistema no
/// contrastan lo suficiente como texto sobre un fondo claro.
struct NoticeLabel: View {
    enum Kind {
        case success
        case warning
        case information
    }

    let message: String
    let kind: Kind

    var body: some View {
        Label {
            Text(message)
        } icon: {
            Image(systemName: symbolName).foregroundStyle(color)
        }
    }

    private var symbolName: String {
        switch kind {
        case .success: "checkmark.circle.fill"
        case .warning: "exclamationmark.triangle.fill"
        case .information: "info.circle"
        }
    }

    private var color: Color {
        kind == .success ? .green : .orange
    }
}
