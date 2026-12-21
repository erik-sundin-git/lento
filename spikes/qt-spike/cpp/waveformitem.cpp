// SPDX-License-Identifier: GPL-3.0-or-later
#include "qt-spike/cpp/waveformitem.h"

#include "qt-spike/src/wave.cxx.h"

#include <QtCore/QCoreApplication>
#include <QtGui/QAccessible>
#include <QtGui/QGuiApplication>
#include <QtQml/qqml.h>
#include <QtQuick/QQuickWindow>
#include <QtQuick/QSGFlatColorMaterial>
#include <QtQuick/QSGGeometryNode>
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>

namespace {
double nowMs(const QElapsedTimer &t) { return t.nsecsElapsed() / 1e6; }
}

WaveformItem::WaveformItem(QQuickItem *parent) : QQuickItem(parent)
{
    setFlag(ItemHasContents, true);
    m_channels = int(spike::wave_channels());
    m_viewLen = duration();
    m_clock.start();
}

double WaveformItem::duration() const { return spike::wave_duration(); }

void WaveformItem::clampView()
{
    m_viewLen = std::clamp(m_viewLen, 0.2, duration());
    m_viewStart = std::clamp(m_viewStart, 0.0, std::max(0.0, duration() - m_viewLen));
}

void WaveformItem::setViewStart(double v)
{
    m_viewStart = v;
    clampView();
    emit viewChanged();
    polish();
}

void WaveformItem::setViewLen(double v)
{
    m_viewLen = v;
    clampView();
    emit viewChanged();
    polish();
}

void WaveformItem::geometryChange(const QRectF &n, const QRectF &o)
{
    QQuickItem::geometryChange(n, o);
    polish();
}

void WaveformItem::itemChange(ItemChange change, const ItemChangeData &data)
{
    QQuickItem::itemChange(change, data);
    if (change == ItemDevicePixelRatioHasChanged || change == ItemSceneChange)
        polish();
}

void WaveformItem::updatePolish()
{
    QElapsedTimer t;
    t.start();
    m_dpr = window() ? window()->effectiveDevicePixelRatio() : 1.0;
    // One column per physical pixel.
    const int cols = std::max(1, int(std::lround(width() * m_dpr)));
    m_colCount = cols;
    m_cols.resize(size_t(cols) * 2 * m_channels);
    spike::wave_fill(m_viewStart, m_viewLen, size_t(cols),
                     rust::Slice<float>(m_cols.data(), m_cols.size()));
    m_lastValid = spike::wave_valid();
    const double ms = nowMs(t);
    if (m_running) {
        m_polish.push_back(ms);
        m_pendingCpu += ms;
    }
    update();
}

QSGNode *WaveformItem::updatePaintNode(QSGNode *old, UpdatePaintNodeData *)
{
    QElapsedTimer t;
    t.start();
    QSGNode *root = old;
    if (!root) {
        root = new QSGNode;
        for (int ch = 0; ch < m_channels; ++ch) {
            auto *n = new QSGGeometryNode;
            auto *g = new QSGGeometry(QSGGeometry::defaultAttributes_Point2D(), 0);
            g->setDrawingMode(QSGGeometry::DrawTriangleStrip);
            g->setVertexDataPattern(QSGGeometry::StreamPattern);
            n->setGeometry(g);
            n->setFlag(QSGNode::OwnsGeometry);
            auto *m = new QSGFlatColorMaterial;
            m->setColor(QColor(0x4c, 0x9a, 0xff));
            n->setMaterial(m);
            n->setFlag(QSGNode::OwnsMaterial);
            root->appendChildNode(n);
        }
    }
    const int cols = m_colCount;
    const float laneH = float(height()) / float(std::max(1, m_channels));
    const float px = float(1.0 / m_dpr);
    int ch = 0;
    for (QSGNode *c = root->firstChild(); c; c = c->nextSibling(), ++ch) {
        auto *n = static_cast<QSGGeometryNode *>(c);
        QSGGeometry *g = n->geometry();
        if (g->vertexCount() != cols * 2)
            g->allocate(cols * 2);  // only when the width changes
        auto *v = g->vertexDataAsPoint2D();
        const float mid = laneH * (ch + 0.5f), amp = laneH * 0.45f;
        const float *src = m_cols.data() + size_t(ch) * cols * 2;
        for (int i = 0; i < cols; ++i) {
            const float x = i * px;
            const float y0 = mid - src[2 * i + 1] * amp;
            const float y1 = std::max(mid - src[2 * i] * amp, y0 + px);
            v[2 * i].set(x, y0);
            v[2 * i + 1].set(x, y1);
        }
        n->markDirty(QSGNode::DirtyGeometry);
    }
    if (m_running)
        m_sync.push_back(nowMs(t));
    return root;
}

void WaveformItem::startAutoRun(double secs)
{
    if (!window() || m_running)
        return;
    m_runSecs = std::min(secs, 10.0);
    const size_t cap = size_t(m_runSecs * 300) + 64;  // no reallocation during the run
    for (auto *v : {&m_swap, &m_frameCpu, &m_tickAt, &m_polish, &m_sync})
        v->reserve(cap);
    m_running = true;
    m_clock.restart();
    // Render thread: timestamp each presented frame (vector is preallocated; the GUI thread
    // only reads it after the run, once the window is gone).
    connect(window(), &QQuickWindow::frameSwapped, this,
            [this] { if (m_swap.size() < m_swap.capacity()) m_swap.push_back(nowMs(m_clock)); },
            Qt::DirectConnection);
}

void WaveformItem::tick()
{
    if (!m_running)
        return;
    QElapsedTimer t;
    t.start();
    if (m_pendingCpu > 0.0 || !m_frameCpu.empty())
        m_frameCpu.push_back(m_pendingCpu);
    m_pendingCpu = 0.0;
    m_tickAt.push_back(nowMs(m_clock));
    const double el = m_tickAt.back() / 1e3;
    // Exponential zoom from 600 s to 0.2 s over the first 75 % of the run, centred on the
    // playhead; same as the egui spike (ADR 0004).
    const double k = std::min(1.0, el / (m_runSecs * 0.75));
    m_viewLen = 600.0 * std::pow(0.2 / 600.0, k);
    m_playhead = 29.0 + el;
    if (el > 1.0 && m_loopB == 0.0) {
        m_loopA = 30.0;
        m_loopB = 31.5;
        emit loopChanged();
    }
    if (m_loopB > m_loopA && m_playhead > m_loopA)
        m_playhead = m_loopA + std::fmod(m_playhead - m_loopA, m_loopB - m_loopA);
    m_viewStart = m_playhead - m_viewLen * 0.5;
    clampView();
    emit viewChanged();
    emit playheadChanged();
    polish();
    m_pendingCpu += nowMs(t);
    if (el > m_runSecs)
        finishRun();
}

QString WaveformItem::a11yReport()
{
    QAccessible::setActive(true);
    QAccessibleInterface *a = QAccessible::queryAccessibleInterface(this);
    if (!a)
        return QStringLiteral("no QAccessibleInterface");
    QAccessibleInterface *p = a->parent();
    return QStringLiteral("role=%1 name=\"%2\" description=\"%3\" focusable=%4 parentRole=%5 "
                          "children=%6")
        .arg(int(a->role()))
        .arg(a->text(QAccessible::Name), a->text(QAccessible::Description))
        .arg(a->state().focusable)
        .arg(p ? int(p->role()) : -1)
        .arg(a->childCount());
}

static void printStats(const char *name, std::vector<double> v)
{
    if (v.empty()) {
        std::printf("%s: n/a\n", name);
        return;
    }
    std::sort(v.begin(), v.end());
    double sum = 0;
    for (double x : v)
        sum += x;
    std::printf("%s: n=%zu mean %.2f p50 %.2f p99 %.2f max %.2f ms\n", name, v.size(),
                sum / v.size(), v[v.size() / 2], v[v.size() * 99 / 100], v.back());
}

void WaveformItem::finishRun()
{
    m_running = false;
    disconnect(window(), nullptr, this, nullptr);
    window()->hide();  // stops the render thread before we read m_swap
    std::vector<double> iv;
    for (size_t i = 1; i < m_swap.size(); ++i)
        iv.push_back(m_swap[i] - m_swap[i - 1]);
    std::vector<double> ti;
    for (size_t i = 1; i < m_tickAt.size(); ++i)
        ti.push_back(m_tickAt[i] - m_tickAt[i - 1]);
    const double span = m_swap.size() > 1 ? (m_swap.back() - m_swap.front()) / 1e3 : 0.0;
    size_t late = std::count_if(iv.begin(), iv.end(), [](double x) { return x > 20.0; });
    const char *rhi = std::getenv("QSG_RHI_BACKEND");
    std::printf("rhi: %s\n", rhi ? rhi : "default");
    std::printf("platform: %s, dpr %.2f, %d columns, peaks %.0f%%\n",
                qPrintable(QGuiApplication::platformName()), m_dpr, m_colCount,
                100.0 * m_lastValid);
    size_t missed = std::count_if(iv.begin(), iv.end(), [](double x) { return x > 25.0; });
    size_t early = std::count_if(iv.begin(), iv.end(), [](double x) { return x < 12.0; });
    std::printf("frames: %zu, avg fps %.1f, later than 20 ms: %zu, >25 ms (missed vsync): "
                "%zu, <12 ms: %zu\n",
                m_swap.size(), span > 0 ? (m_swap.size() - 1) / span : 0.0, late, missed, early);
    printStats("frame interval (frameSwapped, render thread)", iv);
    printStats("tick interval (FrameAnimation, GUI thread)", ti);
    printStats("GUI thread per frame (tick + polish)", m_frameCpu);
    printStats("updatePolish (columns)", m_polish);
    printStats("updatePaintNode (render thread, GUI blocked)", m_sync);
    std::fflush(stdout);
    QCoreApplication::quit();
}

namespace spike {
void register_waveform_item() { qmlRegisterType<WaveformItem>("SpikeWave", 1, 0, "WaveformItem"); }
}
