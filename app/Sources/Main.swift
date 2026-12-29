import Foundation

/// La app, salvo cuando la versión anterior la ejecuta para entregarle las contraseñas.
@main
enum Main {
    static func main() async {
        if CommandLine.arguments.contains(PasswordHandover.argument) {
            await PasswordHandover.receive(into: KeychainStore())
        } else {
            ComalliApp.main()
        }
    }
}
