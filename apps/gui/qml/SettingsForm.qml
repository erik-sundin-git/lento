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
    // Q21: the `PlayerModel` the playback settings go to (null: only saved, as in the
    // snapshot root).
    property var player: null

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

    // Q21: a playback value changed: apply it to the player, then write the config.
    function playback(key: string): void {
        if (root.player)
            root.player.applyPlayback(key, settings[{ quality: "quality", crossfade: "crossfadeMs",
                nudge: "nudgeMs", preroll: "preRoll", countin: "countIn", offset: "offsetMs" }[key]])
        settings.savePlayback()
    }

    spacing: LentoStyle.spacing

    // A number box; `scale` 10 shows tenths (the model holds the real value).
    component Spin: SpinBox {
        property int tenths: 1
        Layout.fillWidth: true
        Layout.preferredHeight: LentoStyle.minControl
        font.pixelSize: LentoStyle.fontSize
        editable: true
        textFromValue: (v, loc) => tenths > 1 ? (v / tenths).toFixed(1) : String(v)
        valueFromText: (t, loc) => Math.round(parseFloat(t.replace(",", ".")) * tenths)
    }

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
        text: Tr.t("settings-playback")
    }
    Row2 {
        label: Tr.t("settings-quality")
        ComboBox {
            objectName: "settingsQuality"
            Layout.fillWidth: true
            Layout.preferredHeight: LentoStyle.minControl
            font.pixelSize: LentoStyle.fontSize
            model: [Tr.t("settings-quality-best"), Tr.t("settings-quality-fast")]
            currentIndex: settings.quality
            onActivated: index => {
                settings.quality = index
                root.playback("quality")
            }
            Accessible.name: Tr.t("settings-quality")
        }
    }
    Row2 {
        label: Tr.t("settings-crossfade")
        Spin {
            objectName: "settingsCrossfade"
            from: 5
            to: 20
            value: Math.round(settings.crossfadeMs)
            onValueModified: {
                settings.crossfadeMs = value
                root.playback("crossfade")
            }
            Accessible.name: Tr.t("settings-crossfade")
        }
    }
    Row2 {
        label: Tr.t("settings-nudge")
        Spin {
            objectName: "settingsNudge"
            from: 1
            to: 100
            value: settings.nudgeMs
            onValueModified: {
                settings.nudgeMs = value
                root.playback("nudge")
            }
            Accessible.name: Tr.t("settings-nudge")
        }
    }
    Row2 {
        label: Tr.t("settings-pre-roll")
        Spin {
            objectName: "settingsPreRoll"
            tenths: 10
            from: 0
            to: 100
            value: Math.round(settings.preRoll * 10)
            onValueModified: {
                settings.preRoll = value / 10
                root.playback("preroll")
            }
            Accessible.name: Tr.t("settings-pre-roll")
        }
    }
    Row2 {
        label: Tr.t("settings-count-in")
        Spin {
            objectName: "settingsCountIn"
            from: 0
            to: 8
            value: settings.countIn
            onValueModified: {
                settings.countIn = value
                root.playback("countin")
            }
            Accessible.name: Tr.t("settings-count-in")
        }
    }
    Row2 {
        label: Tr.t("settings-rewind")
        Spin {
            objectName: "settingsRewind"
            tenths: 10
            from: 0
            to: 100
            value: Math.round(settings.rewind * 10)
            onValueModified: {
                settings.rewind = value / 10
                if (root.player)
                    root.player.setRewindOnStop(settings.rewind)
            }
            Accessible.name: Tr.t("settings-rewind")
        }
    }
    Row2 {
        label: Tr.t("settings-offset", { ms: settings.offsetMs })
        Spin {
            objectName: "settingsOffset"
            from: -500
            to: 500
            stepSize: 5
            value: settings.offsetMs
            onValueModified: {
                settings.offsetMs = value
                root.playback("offset")
            }
            Accessible.name: Tr.t("settings-offset", { ms: settings.offsetMs })
        }
    }
    Label {
        text: Tr.t("settings-offset-hint")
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
        text: Tr.t("settings-buffer-hint")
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
