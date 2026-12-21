// SPDX-License-Identifier: GPL-3.0-or-later
// S3: a scene-graph waveform item. Columns are computed in updatePolish() (GUI thread) into
// a reused buffer; updatePaintNode() (render thread, GUI blocked) only copies them into
// two triangle-strip geometry nodes (one per channel).
#pragma once

#include <QtQuick/QQuickItem>
#include <QtCore/QElapsedTimer>
#include <vector>

class WaveformItem : public QQuickItem
{
    Q_OBJECT
    Q_PROPERTY(double viewStart READ viewStart WRITE setViewStart NOTIFY viewChanged)
    Q_PROPERTY(double viewLen READ viewLen WRITE setViewLen NOTIFY viewChanged)
    Q_PROPERTY(double playhead READ playhead NOTIFY playheadChanged)
    Q_PROPERTY(double loopA READ loopA NOTIFY loopChanged)
    Q_PROPERTY(double loopB READ loopB NOTIFY loopChanged)
    Q_PROPERTY(double duration READ duration CONSTANT)

public:
    explicit WaveformItem(QQuickItem *parent = nullptr);

    double viewStart() const { return m_viewStart; }
    double viewLen() const { return m_viewLen; }
    double playhead() const { return m_playhead; }
    double loopA() const { return m_loopA; }
    double loopB() const { return m_loopB; }
    double duration() const;
    void setViewStart(double v);
    void setViewLen(double v);

    /// ADR 0004's run: zoom exponentially 600 s -> 0.2 s over 75 % of `secs`, playhead
    /// moving, a loop appears after 1 s; then print timings and quit the app.
    Q_INVOKABLE void startAutoRun(double secs);
    /// One auto-run step; QML calls it from a FrameAnimation (once per frame).
    Q_INVOKABLE void tick();
    /// S4: what the accessibility layer sees for this item (QAccessible interface).
    Q_INVOKABLE QString a11yReport();

signals:
    void viewChanged();
    void playheadChanged();
    void loopChanged();

protected:
    void updatePolish() override;
    QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *) override;
    void geometryChange(const QRectF &n, const QRectF &o) override;
    void itemChange(ItemChange change, const ItemChangeData &data) override;

private:
    void finishRun();
    void clampView();

    double m_viewStart = 0.0;
    double m_viewLen = 600.0;
    double m_playhead = 0.0;
    double m_loopA = 0.0, m_loopB = 0.0;

    std::vector<float> m_cols;  // [ch][col][min,max], reused
    int m_colCount = 0;
    int m_channels = 0;
    double m_dpr = 1.0;
    double m_lastValid = -1.0;

    // Auto run.
    bool m_running = false;
    double m_runSecs = 8.0;
    QElapsedTimer m_clock;
    std::vector<double> m_swap;      // frameSwapped timestamps (render thread), ms
    std::vector<double> m_frameCpu;  // GUI thread per frame: tick + polish, ms
    std::vector<double> m_tickAt;    // tick() timestamps (GUI thread), ms
    std::vector<double> m_polish;    // updatePolish, ms
    std::vector<double> m_sync;      // updatePaintNode, ms
    double m_pendingCpu = 0.0;
};

namespace spike {
void register_waveform_item();
}
