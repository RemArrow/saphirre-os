import QtQuick
import org.kde.ksysguard.sensors as Sensors
import org.kde.ksysguard.formatter as Formatter

Item {
    id: vitals

    // The tree arrives in batches and can change when devices come and go.
    Sensors.SensorTreeModel {
        id: tree
        onModelReset: scan.restart()
        onRowsInserted: scan.restart()
        onRowsRemoved: scan.restart()
        onDataChanged: scan.restart()
    }
    Timer {
        id: scan
        interval: 300
        running: true
        onTriggered: vitals.discover(tree)
    }

    function discover(model) {
        const ids = []
        function walk(parent) {
            const count = parent ? model.rowCount(parent) : model.rowCount()
            for (let row = 0; row < count; ++row) {
                const index = parent ? model.index(row, 0, parent) : model.index(row, 0)
                const id = model.data(index, Sensors.SensorTreeModel.SensorId)
                if (id) ids.push(id)
                if (model.rowCount(index)) walk(index)
            }
        }
        walk(null)

        const batteries = ids.filter(id => /^power\/.+\/chargePercentage$/.test(id))
        function rateFor(id) { return id.replace(/chargePercentage$/, "chargeRate") }
        const battery = batteries.find(id => ids.includes(rateFor(id))) || batteries[0] || ""
        charge.sensorId = battery
        rate.sensorId = ids.includes(rateFor(battery)) ? rateFor(battery) : ""
        fanSpeed.sensorId = ids.find(id => /\/[^/]*fan[0-9_ -]*(speed|rpm|input)?[0-9]*$/i.test(id)) || ""
    }

    component Reading: Sensors.Sensor {
        enabled: sensorId !== ""
        updateRateLimit: 2000
        readonly property bool available: enabled && status === Sensors.Sensor.Ready
            && value !== null && value !== undefined && value !== "" && isFinite(Number(value))
        readonly property real number: available ? Number(value) : 0
    }
    Reading { id: usage; sensorId: "cpu/all/usage"; updateRateLimit: 1000 }
    Reading { id: average; sensorId: "cpu/all/averageTemperature" }
    Reading { id: maximum; sensorId: "cpu/all/maximumTemperature" }
    Reading { id: fanSpeed }
    Reading { id: charge; updateRateLimit: 5000 }
    Reading { id: rate; updateRateLimit: 5000 }

    readonly property real cpu: usage.number
    readonly property real temp: average.number > 0 ? average.number : maximum.number
    readonly property real fan: fanSpeed.unit === Formatter.Units.UnitRpm ? fanSpeed.number : 0
    readonly property bool charging: rate.number > 0
    readonly property bool batteryLow: charge.available && charge.number >= 0 && charge.number < 15 && !charging
    readonly property string summary: [
        usage.available ? "CPU " + Math.round(cpu) + "%" : "",
        temp > 0 ? Math.round(temp) + "°C" : "",
        fan > 0 ? "fan " + Math.round(fan) + " rpm" : "",
        charge.available ? "battery " + Math.round(charge.number) + "%" + (charging ? " ⚡" : "") : ""
    ].filter(s => s).join("  ·  ")
}
