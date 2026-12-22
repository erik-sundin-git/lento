// SPDX-License-Identifier: GPL-3.0-or-later
// Test helper (Q16): lets a Qt Quick Test read the `QAccessible` tree of the running app, the
// same tree an AT-SPI bridge would publish, without a bus. Registered only by `lento_qmltest`
// as the singleton `A11yProbe` of the module `org.lento.a11y`.
#pragma once

#include <QtCore/QObject>
#include <QtCore/QVariantList>

class A11yProbe : public QObject
{
    Q_OBJECT

public:
    explicit A11yProbe(QObject *parent = nullptr);

    /// Depth-first walk below `root` (an item or a window). One map per accessible node:
    /// `name`, `role` (the `QAccessible::Role` enum name), `value`, `description`, `focusable`,
    /// `focused`, `invisible`, `offscreen`, `depth`. Empty when `root` has no interface.
    Q_INVOKABLE QVariantList tree(QObject *root) const;
    /// The same map for `root` itself (empty map without an interface).
    Q_INVOKABLE QVariantMap describe(QObject *root) const;
};
