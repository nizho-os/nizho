import QtQuick
import QtTest
import "../../desktop/plasma-launcher/contents/ui/Calc.js" as Calc

// The launcher's "=" calculator. It must work out ordinary sums and refuse anything else.
TestCase {
    name: "LauncherCalc"

    function test_sums_data() {
        return [
            { tag: "precedence", text: "2+3*4", want: 14 },
            { tag: "brackets", text: "12*(3+4)/2", want: 42 },
            { tag: "power", text: "2^10", want: 1024 },
            { tag: "remainder", text: "17%5", want: 2 },
            { tag: "minus first", text: "-3+5", want: 2 },
            { tag: "decimal comma", text: "1,5*2", want: 3 },
            { tag: "times and divide signs", text: "6×7÷2", want: 21 },
            { tag: "spaces", text: " 1234 / 2 ", want: 617 },
        ]
    }
    function test_sums(d) {
        compare(Calc.evaluate(d.text), d.want)
    }

    // "1,000" is a thousand where the decimal sign is a point, and one with three decimals where it is a comma.
    function test_thousands_data() {
        return [
            { tag: "thousand", text: "1,000*2", point: ".", want: 2000 },
            { tag: "lakh", text: "1,00,000/4", point: ".", want: 25000 },
            { tag: "with decimals", text: "12,345.5+1", point: ".", want: 12346.5 },
            { tag: "comma as a decimal sign all the same", text: "1,5*2", point: ".", want: 3 },
            { tag: "comma country, decimals", text: "1,000*2", point: ",", want: 2 },
            { tag: "comma country, thousand", text: "1.000.000/4", point: ",", want: 250000 },
            { tag: "comma country, both", text: "12.345,5+1", point: ",", want: 12346.5 },
            { tag: "comma country, a point", text: "1.5*2", point: ",", want: 3 },
            { tag: "neither", text: "1,2,3", point: ".", want: null },
        ]
    }
    function test_thousands(d) {
        compare(Calc.evaluate(d.text, d.point), d.want)
    }

    function test_not_sums_data() {
        return [
            { tag: "empty", text: "" },
            { tag: "letters", text: "firefox" },
            { tag: "trailing operator", text: "12+" },
            { tag: "open bracket", text: "(1+2" },
            { tag: "divide by zero", text: "1/0" },
            { tag: "code", text: "alert(1)" },
            { tag: "two dots", text: "1.2.3" },
        ]
    }
    function test_not_sums(d) {
        compare(Calc.evaluate(d.text), null)
    }

    function test_format() {
        compare(Calc.format(0.1 + 0.2), "0.3")
        compare(Calc.format(10 / 3), "3.33333333333")
        // A whole number is shown in full, and one too large to be exact says so.
        compare(Calc.format(12345678 * 87654321), "1082152022374638")
        compare(Calc.format(1234567890123), "1234567890123")
        compare(Calc.format(Math.pow(2, 64)), "1.84467440737e+19")
    }
}
