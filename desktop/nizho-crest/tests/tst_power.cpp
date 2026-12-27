// When the battery counts as low: UPower's values, and the menu's own limit.
#include "../power.h"
#include <QFile>
#include <QTest>

class TstPower : public QObject
{
    Q_OBJECT
private slots:
    void low_data()
    {
        QTest::addColumn<bool>("present");
        QTest::addColumn<uint>("type");
        QTest::addColumn<uint>("state");
        QTest::addColumn<double>("percent");
        QTest::addColumn<bool>("onBattery");
        QTest::addColumn<bool>("low");
        QTest::newRow("21") << true << 2u << 2u << 21.0 << true << false;
        QTest::newRow("20.6 is shown as 21") << true << 2u << 2u << 20.6 << true << false;
        QTest::newRow("20") << true << 2u << 2u << 20.0 << true << true;
        QTest::newRow("20.4 is shown as 20") << true << 2u << 2u << 20.4 << true << true;
        QTest::newRow("0") << true << 2u << 2u << 0.0 << true << true;
        QTest::newRow("charging") << true << 2u << 1u << 10.0 << false << false;
        QTest::newRow("the charger is in, not charging") << true << 2u << 5u << 10.0 << false << false;
        QTest::newRow("no battery") << false << 0u << 0u << 0.0 << false << false;
        QTest::newRow("a supply that is no battery") << true << 3u << 2u << 5.0 << true << false;
        QTest::newRow("nothing known yet") << true << 2u << 0u << 0.0 << true << false;
    }
    void low()
    {
        QFETCH(bool, present); QFETCH(uint, type); QFETCH(uint, state); QFETCH(double, percent); QFETCH(bool, onBattery);
        QTEST(Power::lowFrom({{QStringLiteral("IsPresent"), present}, {QStringLiteral("Type"), type}, {QStringLiteral("State"), state},
                              {QStringLiteral("Percentage"), percent}}, onBattery), "low");
    }
    void nothingHeard() { QVERIFY(!Power::lowFrom({}, true)); }
    void sameLimitAsTheMenu()
    {
        QFile f(QFINDTESTDATA("../../plasma-quicksettings/contents/ui/MenuText.js"));
        QVERIFY(f.open(QIODevice::ReadOnly));
        QVERIFY(f.readAll().contains("var LOW = " + QByteArray::number(Power::LOW) + " "));
    }
};
QTEST_GUILESS_MAIN(TstPower)
#include "tst_power.moc"
