import QtQuick
import QtQuick.Layouts
import Saphirre.Ui
import Saphirre.Installer

Page {
    id: page
    required property Engine engine
    readonly property string fullName: nameField.text.trim()
    readonly property string username: userField.text
    readonly property string hostname: hostField.text
    readonly property string password: pass.text
    readonly property bool autologin: auto.checked
    property bool userEdited: false
    ready: !!username && !userField.error && !hostField.error && !!hostname && !nameField.error
           && !!password && password === again.text
    title: qsTr("Create your account")
    intro: qsTr("This account can install software and change system settings.")

    function suggest(name) {
        const first = name.trim().split(/\s+/)[0] || ""
        return first.normalize("NFD").toLowerCase().replace(/[^a-z0-9]/g, "").replace(/^[0-9]+/, "").slice(0, 31)
    }

    component Entry: CutField {
        Layout.fillWidth: true
        Layout.maximumWidth: 460
    }
    Entry {
        id: nameField
        label: qsTr("Your name")
        error: /[:,]/.test(text) ? qsTr("Your name can't contain a colon or a comma.") : ""
        onTextEdited: if (!page.userEdited) userField.text = page.suggest(text)
    }
    Entry {
        id: userField
        label: qsTr("Username")
        inputMethodHints: Qt.ImhNoAutoUppercase | Qt.ImhNoPredictiveText
        error: text ? page.engine.username_problem(text) : ""
        onTextEdited: page.userEdited = true
    }
    Entry {
        id: hostField
        label: qsTr("Computer name")
        text: "saphirre"
        error: text ? page.engine.hostname_problem(text) : ""
    }
    Entry { id: pass; label: qsTr("Password"); echoMode: TextInput.Password }
    Entry {
        id: again
        label: qsTr("Repeat the password")
        echoMode: TextInput.Password
        error: text && text !== pass.text ? qsTr("The passwords don't match.") : ""
    }
    CutCheck { id: auto; text: qsTr("Sign in automatically") }
}
