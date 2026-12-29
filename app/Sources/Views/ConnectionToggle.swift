import SwiftUI

struct ConnectionToggle: View {
    @Environment(ConnectionLibrary.self) private var library
    let profile: ConnectionProfile

    var body: some View {
        let status = library.status(of: profile.id)
        if status.isConnected {
            Button("Desconectar") {
                Task { await library.disconnect(profile.id) }
            }
        } else {
            Button("Conectar") {
                Task { await library.connect(profile) }
            }
            .disabled(status == .connecting)
        }
    }
}
