// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.lento.app

// The settings controls (SPEC-GUI-015, SPEC-GUI-030, SPEC-GUI-031). Theme, UI scale and
// language apply at once (`LentoStyle`, `Tr`); every change is saved to the config file. The
// controls style and the output device apply after a restart.
ColumnLayout {
    id: root

    property alias model: settings

    readonly property var scales: [75, 100, 125, 150, 175, 200]
    readonly property var themes: ["system", "light", "dark", "high-contrast"]
    readonly property var languages: ["auto", "en", "sv"]

    SettingsModel {
        id: settings
    }

    function indexOfScale(): int {
        const pct = settings.uiScale * 100
        let best = 0
        for (let i = 1; i < scales.length; i++)
            if (Math.abs(scales[i] - pct) < Math.abs(scales[best] - pct))
                best = i
        return best
    }

    // Apply the model's values to the running window, then write them to the config.
    function commit(): void {
        LentoStyle.theme = settings.theme
        LentoStyle.uiScale = settings.uiScale
        Tr.setLanguage(settings.language)
        settings.save()
    }

    spacing: LentoStyle.spacing

    component Heading: Label {
        color: LentoStyle.text
        font.bold: true
        font.pixelSize: LentoStyle.fontSize
        Layout.topMargin: LentoStyle.spacing
    }

    component Row2: RowLayout {
        property alias label: lab.text
        default property alias content: holder.data
        Layout.fillWidth: true
        spacing: LentoStyle.spacing
        Label {
            id: lab
            color: LentoStyle.text
            font.pixelSize: LentoStyle.fontSize
            Layout.preferredWidth: 160 * LentoStyle.scale
            elide: Text.ElideRight
        }
        RowLayout {
            id: holder
            Layout.fillWidth: true
        }
    }

    Heading {
        text: Tr.t("settings-appearance")
    }
    Row2 {
        label: Tr.t("settings-theme")
        ComboBox {
            id: theme
            objectName: "settingsTheme"
            Layout.fillWidth: true
            Layout.preferredHeight: LentoStyle.minControl
            font.pixelSize: LentoStyle.fontSize
            model: [Tr.t("settings-theme-system"), Tr.t("settings-theme-light"),
                    Tr.t("settings-theme-dark"), Tr.t("settings-theme-high-contrast")]
            currentIndex: Math.max(0, root.themes.indexOf(settings.theme))
            onActivated: index => {
                settings.theme = root.themes[index]
                root.commit()
            }
            Accessible.name: Tr.t("settings-theme")
        }
    }
    Row2 {
        label: Tr.t("settings-ui-scale")
        ComboBox {
            id: scale
            objectName: "settingsScale"
            Layout.fillWidth: true
            Layout.preferredHeight: LentoStyle.minControl
            font.pixelSize: LentoStyle.fontSize
            model: root.scales.map(p => Tr.t("qt-settings-scale-value", { percent: p }))
            currentIndex: root.indexOfScale()
            onActivated: index => {
                settings.uiScale = root.scales[index] / 100
                root.commit()
            }
            Accessible.name: Tr.t("settings-ui-scale")
        }
    }
    Row2 {
        label: Tr.t("qt-settings-language")
        ComboBox {
            id: language
            objectName: "settingsLanguage"
            Layout.fillWidth: true
            Layout.preferredHeight: LentoStyle.minControl
            font.pixelSize: LentoStyle.fontSize
            model: [Tr.t("qt-settings-language-auto"), "English", "Svenska"]
            currentIndex: Math.max(0, root.languages.indexOf(settings.language))
            onActivated: index => {
                settings.language = root.languages[index]
                root.commit()
            }
            Accessible.name: Tr.t("qt-settings-language")
        }
    }
    Row2 {
        label: Tr.t("qt-settings-style")
        TextField {
            id: style
            objectName: "settingsStyle"
            Layout.fillWidth: true
            Layout.preferredHeight: LentoStyle.minControl
            font.pixelSize: LentoStyle.fontSize
            text: settings.style
            onEditingFinished: {
                settings.style = text
                root.commit()
            }
            Accessible.name: Tr.t("qt-settings-style")
            Accessible.description: Tr.t("qt-settings-style-hint")
        }
    }
    Label {
        text: Tr.t("qt-settings-style-hint")
        Layout.fillWidth: true
        wrapMode: Text.Wrap
        color: LentoStyle.textDim
        font.pixelSize: LentoStyle.fontSize
    }

    Heading {
        text: Tr.t("settings-output")
    }
    Row2 {
        label: Tr.t("settings-device")
        TextField {
            id: device
            objectName: "settingsDevice"
            Layout.fillWidth: true
            Layout.preferredHeight: LentoStyle.minControl
            font.pixelSize: LentoStyle.fontSize
            text: settings.device
            onEditingFinished: {
                settings.device = text
                root.commit()
            }
            Accessible.name: Tr.t("settings-device")
            Accessible.description: Tr.t("settings-device-hint")
        }
    }
    Label {
        text: Tr.t("settings-device-hint")
        Layout.fillWidth: true
        wrapMode: Text.Wrap
        color: LentoStyle.textDim
        font.pixelSize: LentoStyle.fontSize
    }
    Label {
        text: Tr.t("qt-settings-saved-hint")
        Layout.fillWidth: true
        wrapMode: Text.Wrap
        color: LentoStyle.textDim
        font.pixelSize: LentoStyle.fontSize
        Layout.topMargin: LentoStyle.spacing
    }
}
