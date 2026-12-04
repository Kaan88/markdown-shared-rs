# A UI Automation client run against examples/popup_access (roadmap TK-5): it opens a menu with
# a submenu, a drop-down, a combo box and the palette through UIA's ExpandCollapse, reads their
# rows (name, control type, toggle, selection and expand state, rectangle), chooses rows with
# Invoke and SelectionItem.Select, checks that the app saw each choice and closed the popup, that
# Collapse on an owner closes its popup, and that an Invoke on the button behind an open menu
# does nothing (and that the app saw the request and refused it), and that focus returns to the
# owner after a choice or a Collapse. Build the example, then run it on the host:
#
#   cargo build --release -p mdshared-ui --features host,a11y --example popup_access
#   powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests\uia\popup_access.ps1 -Exe <path to popup_access.exe>
#
# It needs Windows PowerShell 5.1 (powershell.exe). The window is kept in the background
# (MDSHARED_BACKGROUND=1), so the script does not use the keyboard or take the foreground. Nothing
# waits a fixed time: after each action it polls for the state it expects (WaitFor). It prints
# one PASS or FAIL line per check and exits with the number of failures. The description (UIA's
# FullDescription) is not read: the managed UIA client has no property for it; the unit tests
# (a11y_popup_tests.rs) check it on the tree. Not tried with Narrator.

param([Parameter(Mandatory = $true)][string]$Exe)

Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$AE = [System.Windows.Automation.AutomationElement]
$TS = [System.Windows.Automation.TreeScope]
$P = @{
    Toggle = [System.Windows.Automation.TogglePattern]::Pattern
    Select = [System.Windows.Automation.SelectionItemPattern]::Pattern
    Invoke = [System.Windows.Automation.InvokePattern]::Pattern
    Expand = [System.Windows.Automation.ExpandCollapsePattern]::Pattern
    Value  = [System.Windows.Automation.ValuePattern]::Pattern
}
$script:checks = 0
$script:failures = 0

function Check([string]$name, [bool]$ok, [string]$detail = '') {
    $script:checks++
    if ($ok) { Write-Output "PASS $name $detail" } else { Write-Output "FAIL $name $detail"; $script:failures++ }
}

function SectionFailed([string]$section, $err) {
    Write-Output "FAIL $section stopped: $($err.Exception.Message) at line $($err.InvocationInfo.ScriptLineNumber)"
    $script:failures++
}

function WaitFor([scriptblock]$Cond, [int]$TimeoutMs = 3000, [int]$IntervalMs = 20) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        $r = $null
        try { $r = & $Cond } catch { $r = $null }
        if ($r) { return $r }
        if ($sw.ElapsedMilliseconds -ge $TimeoutMs) { return $r }
        Start-Sleep -Milliseconds $IntervalMs
    }
}

function ById($root, [string]$id) {
    if ($null -eq $root) { return $null }
    $cond = New-Object System.Windows.Automation.PropertyCondition($AE::AutomationIdProperty, $id)
    $root.FindFirst($TS::Descendants, $cond)
}

function ByName($root, [string]$name) {
    if ($null -eq $root) { return $null }
    $cond = New-Object System.Windows.Automation.PropertyCondition($AE::NameProperty, $name)
    $root.FindFirst($TS::Descendants, $cond)
}

function Pattern($el, $pattern) {
    $p = $null
    if ($null -ne $el -and $el.TryGetCurrentPattern($pattern, [ref]$p)) { $p } else { $null }
}

function HasRect($el) {
    $r = $el.Current.BoundingRectangle
    (-not $r.IsEmpty) -and $r.Width -gt 0 -and $r.Height -gt 0
}

function FocusedId {
    try { $AE::FocusedElement.Current.AutomationId } catch { '' }
}

function Kind($el) { $el.Current.ControlType.ProgrammaticName -replace '^ControlType\.', '' }

$HelperClass = 'Winit Thread Event Target'
function FindWindow([int]$procId, [string]$title) {
    $cond = New-Object System.Windows.Automation.AndCondition(
        (New-Object System.Windows.Automation.PropertyCondition($AE::ProcessIdProperty, $procId)),
        (New-Object System.Windows.Automation.PropertyCondition($AE::NameProperty, $title)),
        (New-Object System.Windows.Automation.NotCondition(
            (New-Object System.Windows.Automation.PropertyCondition($AE::ClassNameProperty, $HelperClass)))))
    $AE::RootElement.FindFirst($TS::Children, $cond)
}

$out = Join-Path $env:TEMP 'popup_access_out.txt'
$err = Join-Path $env:TEMP 'popup_access_err.txt'
Remove-Item $out, $err -ErrorAction SilentlyContinue
# The log is read while the app writes it: open it for reading with sharing.
function Log {
    try {
        $fs = [IO.File]::Open($out, 'Open', 'Read', 'ReadWrite')
        $sr = New-Object IO.StreamReader($fs)
        $t = $sr.ReadToEnd(); $sr.Dispose(); $fs.Dispose(); $t
    } catch { '' }
}
function Logged([string]$text) { (Log).Contains($text) }

$env:MDSHARED_BACKGROUND = '1'
$proc = Start-Process -FilePath $Exe -ArgumentList '--seconds', '120' -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
try {
    $win = WaitFor { FindWindow $proc.Id 'mdshared-ui popup access' } 8000
    Check 'window found' ($null -ne $win)
    if ($null -eq $win) { throw 'no window' }

    $actions = WaitFor { ById $win 'Actions' } 5000
    $sort = ById $win 'Sort'
    $font = ById $win 'Font'
    $behind = ById $win 'Behind'
    Check 'owners found' (($null -ne $actions) -and ($null -ne $sort) -and ($null -ne $font) -and ($null -ne $behind))

    # ---- the menu ----------------------------------------------------------------------
    try {
        $x = Pattern $actions $P.Expand
        Check 'the menu button has ExpandCollapse, collapsed' (($null -ne $x) -and $x.Current.ExpandCollapseState -eq 'Collapsed')
        $x.Expand()
        $menu = WaitFor { ById $win 'ActionsMenu' }
        Check 'the open menu is in the tree' ($null -ne $menu)
        Check 'the menu is a Menu' ((Kind $menu) -eq 'Menu')
        Check 'the owner says expanded' ((WaitFor { (Pattern (ById $win 'Actions') $P.Expand).Current.ExpandCollapseState -eq 'Expanded' }) -eq $true)

        $wrap = ByName $menu 'Word wrap'
        $large = ByName $menu 'Large'
        # accesskit_windows maps a check menu item to CheckBox and a radio menu item to RadioButton.
        Check 'Word wrap has a rectangle, as a check box' (($null -ne $wrap) -and (HasRect $wrap) -and (Kind $wrap) -eq 'CheckBox') "(control type $(Kind $wrap))"
        Check 'Large is a radio button' ((Kind $large) -eq 'RadioButton') "(control type $(Kind $large))"
        Check 'a plain row is a menu item' ((Kind (ByName $menu 'Quit')) -eq 'MenuItem')
        $t = Pattern $wrap $P.Toggle
        Check 'Word wrap is on' (($null -ne $t) -and $t.Current.ToggleState -eq 'On')
        $small = ByName $menu 'Small'
        $large = ByName $menu 'Large'
        $s1 = Pattern $small $P.Select
        $s2 = Pattern $large $P.Select
        Check 'the radios are selection items, Large chosen' (($null -ne $s1) -and ($null -ne $s2) -and (-not $s1.Current.IsSelected) -and $s2.Current.IsSelected)
        $export = ByName $menu 'Export'
        Check 'Export is disabled' (($null -ne $export) -and (-not $export.Current.IsEnabled))
        $heading = ByName $menu 'View'
        Check 'the heading is text, not an item' (($null -ne $heading) -and (Kind $heading) -eq 'Text' -and ($null -eq (Pattern $heading $P.Invoke)))
        $recent = ByName $menu 'Open recent'
        $rx = Pattern $recent $P.Expand
        Check 'the submenu row expands and cannot be invoked' (($null -ne $rx) -and $rx.Current.ExpandCollapseState -eq 'Collapsed' -and ($null -eq (Pattern $recent $P.Invoke)))
        $rows = @($wrap, $small, $large, $export, $recent, (ByName $menu 'Quit'))
        Check 'every row has a non-empty rectangle' (@($rows | Where-Object { -not (HasRect $_) }).Count -eq 0)

        $rx.Expand()
        $a = WaitFor { ByName (ById $win 'ActionsMenu') 'a.md' }
        Check 'the submenu opened under its row, with rows' (($null -ne $a) -and (HasRect $a) -and ($null -ne (ByName $menu 'b.md')))
        $rx.Collapse()
        Check 'Collapse on the row closes the submenu' ((WaitFor { $null -eq (ByName (ById $win 'ActionsMenu') 'a.md') }) -eq $true)

        # While the menu is open, a control behind it is refused.
        $before = (Log)
        $threw = $false
        try { (Pattern $behind $P.Invoke).Invoke() } catch { $threw = $true }
        Start-Sleep -Milliseconds 300
        Check 'the request behind the menu reached the app and was refused' ((WaitFor { Logged 'refused' }) -eq $true) "(threw: $threw)"
        Check 'Invoke on the button behind the menu does nothing' (-not (Logged 'behind pressed')) "(threw: $threw)"

        # Collapse on the owner closes the menu with no change.
        (Pattern (ById $win 'Actions') $P.Expand).Collapse()
        Check 'Collapse on the owner closes the menu' ((WaitFor { $null -eq (ById $win 'ActionsMenu') }) -eq $true)
        Check 'and nothing was chosen' (-not (Logged 'chosen'))
        Check 'focus is back on the owner after Collapse' ((WaitFor { (FocusedId) -eq 'Actions' }) -eq $true) "(focused: $(FocusedId))"

        # Open again and choose a row.
        (Pattern (ById $win 'Actions') $P.Expand).Expand()
        $menu = WaitFor { ById $win 'ActionsMenu' }
        $quit = ByName $menu 'Quit'
        (Pattern $quit $P.Invoke).Invoke()
        Check 'Invoke on a row chooses it' ((WaitFor { Logged 'chosen 7' }) -eq $true)
        Check 'the menu closed' ((WaitFor { $null -eq (ById $win 'ActionsMenu') }) -eq $true)
        Check 'focus is back on the owner after a choice' ((WaitFor { (FocusedId) -eq 'Actions' }) -eq $true) "(focused: $(FocusedId))"
        # The page is reachable again.
        (Pattern (ById $win 'Behind') $P.Invoke).Invoke()
        Check 'the button behind works again after the menu closes' ((WaitFor { Logged 'behind pressed 1' }) -eq $true)
    } catch { SectionFailed 'menu' $_ }

    # ---- the drop-down -----------------------------------------------------------------
    try {
        $sort = ById $win 'Sort'
        (Pattern $sort $P.Expand).Expand()
        $list = WaitFor { ById $win 'SortList' }
        Check 'the drop-down list is in the tree' ($null -ne $list)
        Check 'it is a List' ((Kind $list) -eq 'List')
        $name = ByName $list 'Name'
        $size = ByName $list 'Size'
        $date = ByName $list 'Date'
        Check 'three options with rectangles' (($null -ne $name) -and ($null -ne $size) -and ($null -ne $date) -and (HasRect $name) -and (HasRect $size) -and (HasRect $date))
        Check 'the chosen option is selected' ((Pattern $name $P.Select).Current.IsSelected -and (-not (Pattern $date $P.Select).Current.IsSelected))
        Check 'the page stays visible behind the list' ($null -ne (ById $win 'Behind'))
        (Pattern (ById $win 'Sort') $P.Expand).Collapse()
        Check 'Collapse on the drop-down closes the list with no change' ((WaitFor { $null -eq (ById $win 'SortList') }) -eq $true)
        (Pattern (ById $win 'Sort') $P.Expand).Expand()
        $list = WaitFor { ById $win 'SortList' }
        (Pattern (ByName $list 'Date') $P.Select).Select()
        Check 'Select on an option changes the drop-down' ((WaitFor { Logged 'sort changed 2' }) -eq $true)
        Check 'the list closed' ((WaitFor { $null -eq (ById $win 'SortList') }) -eq $true)
        Check 'focus is back on the drop-down' ((WaitFor { (FocusedId) -eq 'Sort' }) -eq $true) "(focused: $(FocusedId))"
        Check 'the drop-down shows the new value' ((Pattern (ById $win 'Sort') $P.Value).Current.Value -eq 'Date')
    } catch { SectionFailed 'drop-down' $_ }

    # ---- the combo box -----------------------------------------------------------------
    try {
        $font = ById $win 'Font'
        (Pattern $font $P.Expand).Expand()
        Check 'the combo list opens' ((WaitFor { $null -ne (ById $win 'FontList') }) -eq $true)
        (Pattern (ById $win 'Font') $P.Expand).Collapse()
        Check 'Collapse on the combo box closes the list' ((WaitFor { $null -eq (ById $win 'FontList') }) -eq $true)
        Check 'and nothing was committed' (-not (Logged 'font committed'))
        (Pattern (ById $win 'Font') $P.Expand).Expand()
        $list = WaitFor { ById $win 'FontList' }
        Check 'the combo list is in the tree with every suggestion' (($null -ne $list) -and ($null -ne (ByName $list 'Cascadia Code')) -and ($null -ne (ByName $list 'Arial')))
        (Pattern (ById $win 'Font') $P.Value).SetValue('Cas')
        Check 'typing filters the list and keeps the row' ((WaitFor { ($null -ne (ByName (ById $win 'FontList') 'Cascadia Code')) -and ($null -eq (ByName (ById $win 'FontList') 'Arial')) }) -eq $true)
        $row = ByName (ById $win 'FontList') 'Cascadia Code'
        Check 'the row has a rectangle' (($null -ne $row) -and (HasRect $row))
        (Pattern $row $P.Select).Select()
        Check 'Select on a suggestion commits it' ((WaitFor { Logged 'font committed Cascadia Code' }) -eq $true)
        Check 'the list closed' ((WaitFor { $null -eq (ById $win 'FontList') }) -eq $true)
        Check 'the field holds the text' ((Pattern (ById $win 'Font') $P.Value).Current.Value -eq 'Cascadia Code')
        Check 'focus is back on the combo box' ((WaitFor { (FocusedId) -eq 'Font' }) -eq $true) "(focused: $(FocusedId))"
    } catch { SectionFailed 'combo box' $_ }

    # ---- the palette -------------------------------------------------------------------
    try {
        (Pattern (ById $win 'PaletteButton') $P.Invoke).Invoke()
        $card = WaitFor { ById $win 'Palette' }
        Check 'the palette is in the tree' ($null -ne $card)
        $query = ById $win 'PaletteQuery'
        $results = ById $win 'PaletteResults'
        Check 'it has a query box and a result list' (($null -ne $query) -and ($null -ne $results) -and (Kind $results) -eq 'List')
        $programs = ByName $results 'Programs'
        $appearance = ByName $results 'Appearance'
        Check 'result rows have rectangles' (($null -ne $programs) -and ($null -ne $appearance) -and (HasRect $programs) -and (HasRect $appearance))
        Check 'the group labels are in the tree' (($null -ne (ByName $results 'Pages')) -and ($null -ne (ByName $results 'Settings')))
        Check 'a disabled entry is disabled' (-not (ByName $results 'Reset').Current.IsEnabled)
        Check 'the page behind the palette is hidden from UIA' ($null -eq (ById $win 'PaletteButton'))
        # The row the palette opens on is the current one; it must be as choosable as any other.
        Check 'result rows are invocable, not selection items (the highlight is not a selection)' (($null -ne (Pattern $programs $P.Invoke)) -and ($null -eq (Pattern $programs $P.Select)))
        (Pattern $programs $P.Invoke).Invoke()
        Check 'Invoke on the current row chooses it' ((WaitFor { Logged 'palette chosen 1' }) -eq $true)
        Check 'the palette closed' ((WaitFor { $null -eq (ById $win 'Palette') }) -eq $true)
        Check 'focus is back on the palette button' ((WaitFor { (FocusedId) -eq 'PaletteButton' }) -eq $true) "(focused: $(FocusedId))"
        (Pattern (ById $win 'PaletteButton') $P.Invoke).Invoke()
        $results = WaitFor { ById $win 'PaletteResults' }
        (Pattern (ByName $results 'Appearance') $P.Invoke).Invoke()
        Check 'Invoke on another result chooses it' ((WaitFor { Logged 'palette chosen 3' }) -eq $true)
        Check 'the palette closed again' ((WaitFor { $null -eq (ById $win 'Palette') }) -eq $true)
    } catch { SectionFailed 'palette' $_ }
}
catch { SectionFailed 'run' $_ }
finally {
    if ($proc -and -not $proc.HasExited) { $proc.Kill() }
    Remove-Item Env:\MDSHARED_BACKGROUND -ErrorAction SilentlyContinue
}

Write-Output "$($script:checks) checks, $($script:failures) failures"
if ($script:failures -gt 0) { Write-Output (Log); Get-Content $err -ErrorAction SilentlyContinue | Select-Object -First 20 }
exit $script:failures
