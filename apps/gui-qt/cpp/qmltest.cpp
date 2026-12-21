// SPDX-License-Identifier: GPL-3.0-or-later
// Qt Quick Test entry for `lento-gui-qt --qmltest <dir>` (tests only). `quick_test_main` makes
// its own QGuiApplication, so this runs instead of the normal app, never beside it.
#include <QtCore/QByteArray>
#include <QtQuickTest/quicktest.h>

extern "C" int lento_qmltest(int argc, char **argv, const char *dir)
{
    if (qEnvironmentVariableIsEmpty("QT_QUICK_CONTROLS_STYLE"))
        qputenv("QT_QUICK_CONTROLS_STYLE", "Fusion");
    return quick_test_main(argc, argv, "lento", dir);
}
