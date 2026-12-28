# Importing Excel binary workbooks

Open an `.xlsb` file with File → Open, drag it onto Cella, or pass it to the CLI.
Cella imports worksheet data into a new workbook and shows the conversion limits.

The import reads worksheet names, visibility, numbers, text, booleans, errors and merged
cells. Live formulas support ordinary cell references (including `$` markers), integers,
decimals, addition, subtraction, multiplication, division, unary plus and minus, and
parentheses. Right-nested expressions such as `=A1/(B1+C1)` retain their grouping.
For example, `=A1*3` recalculates when A1 changes, even after saving as XLSX and reopening.

Unsupported formulas such as `=A1^2` and `=A1%` keep their **last saved results**.
Cella warns that these cells will not recalculate. Their values may already be stale if
the source application did not recalculate before saving.

`SUM`, `AVERAGE`, `MIN`, `MAX` and `COUNT` accept only one rectangular range on the same sheet.
All five were verified by changing inputs, recalculating, saving as XLSX and reopening.
For example, `=SUM(A1:B3)` recalculates. A call with multiple arguments such as
`=SUM(A1:A3,B1:B3)` or a bare range such as `=A1:B3` keeps the cached result instead,
with a warning that it will not recalculate.

Source formatting is omitted: dates, times, percentages and currencies initially display as
their underlying numbers. The workbook's date system is retained. Charts, images, names,
macros and other workbook features are not imported. Cella does not write XLSB files.

Save opens Save As and suggests a new `.xlsx` file. The source XLSB file is not used as the
workbook's save destination; requests to save to `.xlsb` return an error.

```sh
cella-cli info source.xlsb
cella-cli convert source.xlsb imported.xlsx
```

CLI import warnings go to stderr, leaving structured output on stdout available for scripts.
