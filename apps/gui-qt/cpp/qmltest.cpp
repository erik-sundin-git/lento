// SPDX-License-Identifier: GPL-3.0-or-later
// Qt Quick Test entry for `lento-gui-qt --qmltest <dir>` (tests only). `quick_test_main` makes
// its own QGuiApplication, so this runs instead of the normal app, never beside it.
#include <QtCore/QByteArray>
#include <QtQml/QJSEngine>
#include <QtQml/QQmlEngine>
#include <QtQml/qqml.h>
#include <QtQuickTest/quicktest.h>

#include "a11yprobe.h"

extern "C" int lento_qmltest(int argc, char **argv, const char *dir)
{
    if (qEnvironmentVariableIsEmpty("QT_QUICK_CONTROLS_STYLE"))
        qputenv("QT_QUICK_CONTROLS_STYLE", "Fusion");
    // Q16: the `QAccessible` tree for QML tests (`import org.lento.a11y`).
    qmlRegisterSingletonType<A11yProbe>("org.lento.a11y", 1, 0, "A11yProbe",
        [](QQmlEngine *, QJSEngine *) { return new A11yProbe; });
    return quick_test_main(argc, argv, "lento", dir);
}
