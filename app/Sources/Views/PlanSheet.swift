import SwiftUI

struct PlanSheet: View {
    @Environment(\.dismiss) private var dismiss
    let plan: String

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Plan de ejecución").font(.headline).padding()
            CodeEditor(text: .constant(plan), isEditable: false, syntax: nil)
            Divider()
            HStack {
                Text("Es una estimación: la consulta no se ejecutó.").foregroundStyle(.secondary)
                Spacer()
                Button("Copiar") { NSPasteboard.general.replace(with: plan) }
                Button("Cerrar") { dismiss() }.keyboardShortcut(.cancelAction)
            }
            .padding()
        }
        .frame(minWidth: 680, minHeight: 420)
    }
}
