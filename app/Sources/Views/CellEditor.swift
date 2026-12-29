import SwiftUI

/// Muestra el SQL exacto que se ejecutará antes de aplicar el cambio.
struct CellEditor: View {
    @Environment(\.dismiss) private var dismiss
    let cell: EditableCell
    let apply: (String?) async throws -> Void
    @State private var text: String
    @State private var isNull: Bool
    @State private var isApplying = false
    @State private var errorMessage: String?

    init(cell: EditableCell, apply: @escaping (String?) async throws -> Void) {
        self.cell = cell
        self.apply = apply
        _text = State(initialValue: cell.value ?? "")
        _isNull = State(initialValue: cell.value == nil)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Editar \(cell.column)").font(.headline)
            PlainTextEditor(text: $text)
                .frame(height: 110)
                .disabled(isNull)
                .opacity(isNull ? 0.4 : 1)
            Toggle("NULL", isOn: $isNull)
            ScrollView {
                Text(cell.sql(settingTo: newValue))
                    .font(.system(.callout, design: .monospaced))
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(8)
            }
            .frame(height: 90)
            .background(.quaternary, in: .rect(cornerRadius: 6))
            if let errorMessage {
                Text(errorMessage).foregroundStyle(.red)
            }
            HStack {
                Spacer()
                Button("Cancelar", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Aplicar") {
                    Task { await submit() }
                }
                .keyboardShortcut(.return)
                .disabled(isApplying || newValue == cell.value)
                .help("Aplicar (⌘↩)")
            }
        }
        .padding()
        .frame(width: 480)
    }

    private var newValue: String? { isNull ? nil : text }

    private func submit() async {
        isApplying = true
        defer { isApplying = false }
        do {
            try await apply(newValue)
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

/// El editor de código sin colores ni sugerencias: no altera comillas ni guiones.
private struct PlainTextEditor: View {
    @Binding var text: String

    var body: some View {
        CodeEditor(
            text: $text,
            highlightsSyntax: false,
            selectionChanged: { _ in },
            completions: { _, _, _ in nil }
        )
        .border(.separator)
    }
}
