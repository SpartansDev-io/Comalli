import AppKit
import SwiftUI

struct RowJSON: Identifiable {
    let id = UUID()
    let text: String
}

struct RowViewer: View {
    @Environment(\.dismiss) private var dismiss
    let row: RowJSON

    var body: some View {
        VStack(spacing: 0) {
            CodeEditor(text: .constant(row.text), isEditable: false, highlightsSyntax: true)
            Divider()
            HStack {
                Button("Copiar") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(row.text, forType: .string)
                }
                Spacer()
                Button("Cerrar") { dismiss() }
                    .keyboardShortcut(.cancelAction)
            }
            .padding()
        }
        .frame(width: 620, height: 520)
    }
}
