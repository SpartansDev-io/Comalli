import SwiftUI

extension Binding {
    /// Para diálogos que se muestran mientras haya un valor y lo borran al cerrar.
    func isPresent<Wrapped: Sendable>() -> Binding<Bool> where Value == Wrapped? {
        Binding<Bool>(
            get: { wrappedValue != nil },
            set: { if !$0 { wrappedValue = nil } }
        )
    }
}

extension View {
    /// Ejecuta la acción cuando `value` lleva un segundo sin cambiar, para no
    /// escribir en disco con cada tecla.
    func afterPause(
        in value: some Equatable,
        perform action: @escaping @MainActor () async -> Void
    ) -> some View {
        task(id: value) {
            try? await Task.sleep(for: .seconds(1))
            if !Task.isCancelled {
                await action()
            }
        }
    }
}
