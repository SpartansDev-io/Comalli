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

extension Binding where Value == Set<SidebarItem> {
    /// Si está abierto en el árbol. Una búsqueda lo fuerza sin cambiar lo guardado.
    func contains(_ item: SidebarItem, isForced: Bool) -> Binding<Bool> {
        Binding<Bool>(
            get: { isForced || wrappedValue.contains(item) },
            set: { isExpanded in
                if isExpanded {
                    wrappedValue.insert(item)
                } else {
                    wrappedValue.remove(item)
                }
            }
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
