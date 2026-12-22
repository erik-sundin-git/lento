// SPDX-License-Identifier: GPL-3.0-or-later
#include "a11yprobe.h"

#include <QtCore/QMetaEnum>
#include <QtCore/QVariantMap>
#include <QtGui/QAccessible>

namespace {

QVariantMap nodeOf(const QAccessibleInterface *a, int depth)
{
    const QAccessible::State st = a->state();
    QVariantMap m;
    m["name"] = a->text(QAccessible::Name);
    m["role"] = QString::fromLatin1(QMetaEnum::fromType<QAccessible::Role>().valueToKey(a->role()));
    m["value"] = a->text(QAccessible::Value);
    m["description"] = a->text(QAccessible::Description);
    m["focusable"] = st.focusable;
    m["focused"] = st.focused;
    m["invisible"] = st.invisible;
    m["offscreen"] = st.offscreen;
    m["depth"] = depth;
    if (QAccessibleValueInterface *v = const_cast<QAccessibleInterface *>(a)->valueInterface())
        m["number"] = v->currentValue();
    return m;
}

void walk(QAccessibleInterface *a, int depth, QVariantList &out)
{
    if (!a || !a->isValid())
        return;
    out.append(nodeOf(a, depth));
    for (int i = 0; i < a->childCount(); ++i)
        walk(a->child(i), depth + 1, out);
}

} // namespace

A11yProbe::A11yProbe(QObject *parent) : QObject(parent)
{
    QAccessible::setActive(true);
}

QVariantList A11yProbe::tree(QObject *root) const
{
    QVariantList out;
    walk(QAccessible::queryAccessibleInterface(root), 0, out);
    return out;
}

QVariantMap A11yProbe::describe(QObject *root) const
{
    const QAccessibleInterface *a = QAccessible::queryAccessibleInterface(root);
    return a && a->isValid() ? nodeOf(a, 0) : QVariantMap();
}
