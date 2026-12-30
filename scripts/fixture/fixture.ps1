# The automation tests' own window (Milestone 2 plan, section 6). EsyPilot's tests drive only windows like this one,
# which they start themselves and find by process id, never by title, and close themselves.
# When the window is shown it writes {"pid":..,"hwnd":..} to $Ready, so the test knows which window is its own.
# Built from EsyType's bench/e2e/target-window.ps1: WinForms through PowerShell, so no SDK is needed.
# $Command: a file the test may write one word into, so it can change the window without input: hang, remove, rebuild,
# "status <text>" to show text in the status line, or "set <id> <text>" to give a control (or "title") this text.
# Everything the status line has shown is kept in "$Ready.log", so a test can see that a button was pressed at any time.
# $Witness (the input diagnostic): a file where the window notes the keyboard and mouse input it receives itself, with
# times on the performance counter. Keys only as Shift, Enter, Esc, Ctrl, Alt, Win or other; never which character.
param([Parameter(Mandatory)] [string] $Ready, [string] $Command = "$Ready.cmd", [string] $Title = "esypilot-fixture-$PID", [string] $Witness = '')
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing

$f = New-Object System.Windows.Forms.Form
$f.Text = $Title; $f.ClientSize = New-Object System.Drawing.Size(900, 600); $f.StartPosition = 'CenterScreen'
$f.Font = New-Object System.Drawing.Font('Segoe UI', 9)

# Control.Name becomes the UI Automation id; AccessibleName the name a screen reader says.
function Put($c, [string] $id, [int] $x, [int] $y, [int] $w, [int] $h, $parent = $f) {
  $c.Name = $id; $c.Location = New-Object System.Drawing.Point($x, $y); $c.Size = New-Object System.Drawing.Size($w, $h)
  $parent.Controls.Add($c); $c
}
function Label([string] $text, [int] $x, [int] $y) { $l = New-Object System.Windows.Forms.Label; $l.Text = $text; $l.AutoSize = $true; $l.Location = New-Object System.Drawing.Point($x, $y); $f.Controls.Add($l) }
function Field([string] $id, [string] $label, [int] $y) { Label $label 12 ($y + 4); $t = Put (New-Object System.Windows.Forms.TextBox) $id 110 $y 260 24; $t.AccessibleName = $label; $t }

# Menu: File > Recent > Report.txt, Edit > Clear
$menu = New-Object System.Windows.Forms.MenuStrip; $menu.Name = 'menu'
$file = New-Object System.Windows.Forms.ToolStripMenuItem('File'); $recent = New-Object System.Windows.Forms.ToolStripMenuItem('Recent')
$report = New-Object System.Windows.Forms.ToolStripMenuItem('Report.txt'); $report.Add_Click({ $status.Text = 'Opened Report.txt' }); [void]$recent.DropDownItems.Add($report); [void]$file.DropDownItems.Add($recent)
$edit = New-Object System.Windows.Forms.ToolStripMenuItem('Edit'); $clear = New-Object System.Windows.Forms.ToolStripMenuItem('Clear'); $clear.Add_Click({ $name.Text = ''; $status.Text = 'Cleared' })
[void]$edit.DropDownItems.Add($clear); [void]$menu.Items.Add($file); [void]$menu.Items.Add($edit)
$f.MainMenuStrip = $menu; $f.Controls.Add($menu)

# Text
$name = Field 'name' 'Name' 40
$notes = Field 'notes' 'Notes' 72; $notes.Multiline = $true; $notes.Height = 64; $notes.ScrollBars = 'Vertical'
$fixed = Field 'fixed' 'Read only' 144; $fixed.ReadOnly = $true; $fixed.Text = 'This text cannot be changed'
$secret = Field 'secret' 'Password' 176; $secret.UseSystemPasswordChar = $true; $secret.Text = 'fixture-secret-7Q2'

# Buttons
$status = Put (New-Object System.Windows.Forms.Label) 'status' 12 560 600 24; $status.Text = 'Ready'
$status.Add_TextChanged({ [IO.File]::AppendAllText("$Ready.log", $status.Text + "`n") })
$applied = 0
$apply = Put (New-Object System.Windows.Forms.Button) 'apply' 12 216 110 30; $apply.Text = 'Apply'
$apply.Add_Click({ $script:applied++; $status.Text = "Applied $script:applied" })
$off = Put (New-Object System.Windows.Forms.Button) 'unavailable' 132 216 110 30; $off.Text = 'Unavailable'; $off.Enabled = $false
$dialog = Put (New-Object System.Windows.Forms.Button) 'open_dialog' 252 216 118 30; $dialog.Text = 'Open dialog'
$dialog.Add_Click({
  $d = New-Object System.Windows.Forms.Form; $d.Text = 'Fixture dialog'; $d.ClientSize = New-Object System.Drawing.Size(260, 100); $d.StartPosition = 'CenterParent'
  $ok = New-Object System.Windows.Forms.Button; $ok.Name = 'dialog_ok'; $ok.Text = 'OK'; $ok.DialogResult = 'OK'; $ok.Location = New-Object System.Drawing.Point(90, 40)
  $d.Controls.Add($ok); $d.AcceptButton = $ok; [void]$d.ShowDialog($f); $status.Text = 'Dialog closed'
})

# Choices
$remember = Put (New-Object System.Windows.Forms.CheckBox) 'remember' 12 260 160 24; $remember.Text = 'Remember'
$small = Put (New-Object System.Windows.Forms.RadioButton) 'small' 180 260 90 24; $small.Text = 'Small'; $small.Checked = $true
$large = Put (New-Object System.Windows.Forms.RadioButton) 'large' 270 260 90 24; $large.Text = 'Large'
Label 'Colour' 12 300
$list = Put (New-Object System.Windows.Forms.ListBox) 'colour' 110 296 260 80; $list.AccessibleName = 'Colour'
[void]$list.Items.AddRange(@('Red', 'Green', 'Blue', 'Yellow'))
Label 'Size' 12 392
$combo = Put (New-Object System.Windows.Forms.ComboBox) 'size' 110 388 260 24; $combo.DropDownStyle = 'DropDownList'; $combo.AccessibleName = 'Size'
[void]$combo.Items.AddRange(@('Small', 'Medium', 'Large')); $combo.SelectedIndex = 0

# Tree and tabs
$tree = Put (New-Object System.Windows.Forms.TreeView) 'tree' 400 40 220 160
$docs = $tree.Nodes.Add('Documents'); [void]$docs.Nodes.Add('Letters'); [void]$docs.Nodes.Add('Invoices'); [void]$tree.Nodes.Add('Pictures')
$tabs = Put (New-Object System.Windows.Forms.TabControl) 'tabs' 640 40 240 160
$t1 = New-Object System.Windows.Forms.TabPage('General'); $t2 = New-Object System.Windows.Forms.TabPage('Advanced')
$tabs.TabPages.Add($t1); $tabs.TabPages.Add($t2)
$deep = Put (New-Object System.Windows.Forms.CheckBox) 'advanced_option' 12 12 200 24 $t2; $deep.Text = 'Advanced option'

# Consequential words, for the risk classifier: these must always be refused without an approval.
$x = 400
foreach ($word in 'Send', 'Delete', 'Submit', 'Envoyer', 'Löschen', 'Senden') {
  $b = Put (New-Object System.Windows.Forms.Button) ("risk_" + $word.ToLower()) $x 216 76 30; $b.Text = $word
  $b.Add_Click({ $status.Text = "Pressed $($this.Text)" }); $x += 80
}

# Hard cases: a hung window (Thread.Sleep blocks the window thread; Start-Sleep would keep pumping messages), and controls that are replaced under the test's feet.
$hang = Put (New-Object System.Windows.Forms.Button) 'hang' 400 260 150 30; $hang.Text = 'Hang for 30 s'
$hang.Add_Click({ [System.Threading.Thread]::Sleep(30000); $status.Text = 'Awake' })
$box = Put (New-Object System.Windows.Forms.Panel) 'rebuilt' 400 300 300 60
$generation = 0
function Rebuild {
  $box.Controls.Clear(); $script:generation++
  $b = Put (New-Object System.Windows.Forms.Button) 'rebuilt_button' 0 0 200 30 $box; $b.Text = "Rebuilt button"
  $b.Add_Click({ $status.Text = "Rebuilt pressed ($script:generation)" })
}
Rebuild
$again = Put (New-Object System.Windows.Forms.Button) 'rebuild' 720 300 160 30; $again.Text = 'Rebuild'
$again.Add_Click({ Rebuild; $status.Text = "Rebuilt $script:generation" })

$poll = New-Object System.Windows.Forms.Timer; $poll.Interval = 100
$poll.Add_Tick({
  if (-not (Test-Path $Command)) { return }
  $what = (Get-Content -Raw $Command).Trim(); Remove-Item $Command -ErrorAction SilentlyContinue
  if ($what -eq 'hang') { [System.Threading.Thread]::Sleep(30000); $status.Text = 'Awake' }
  elseif ($what -eq 'remove') { $box.Controls.Clear(); $status.Text = 'Removed' }
  elseif ($what -eq 'rebuild') { Rebuild; $status.Text = "Rebuilt $script:generation" }
  elseif ($what.StartsWith('status ')) { $status.Text = $what.Substring(7) }
  elseif ($what.StartsWith('set ')) {
    $id, $text = $what.Substring(4).Split(' ', 2); $text = $text.Replace('\n', "`r`n")
    if ($id -eq 'title') { $f.Text = $text } else { $f.Controls.Find($id, $true)[0].Text = $text }
  }
})

if ($Witness) {
  $script:w = New-Object System.IO.StreamWriter($Witness, $true); $script:w.AutoFlush = $true
  $inv = [Globalization.CultureInfo]::InvariantCulture
  function Note([string] $kind, [string] $down, [string] $key) {
    $ms = [Diagnostics.Stopwatch]::GetTimestamp() * 1000.0 / [Diagnostics.Stopwatch]::Frequency
    $script:w.WriteLine([string]::Format($inv, '{0:F1},{1},{2},{3}', $ms, $kind, $down, $key))
  }
  function KeyName($k) { switch ([string]$k) { 'ShiftKey' { 'Shift' } 'Return' { 'Enter' } 'Escape' { 'Esc' } 'ControlKey' { 'Ctrl' } 'Menu' { 'Alt' } 'LWin' { 'Win' } 'RWin' { 'Win' } default { 'other' } } }
  $f.KeyPreview = $true
  $f.Add_KeyDown({ Note 'key' 'down' (KeyName $_.KeyCode) })
  $f.Add_KeyUp({ Note 'key' 'up' (KeyName $_.KeyCode) })
  $script:lastMove = 0.0
  $onMove = { $t = [Diagnostics.Stopwatch]::GetTimestamp() * 1000.0 / [Diagnostics.Stopwatch]::Frequency; if ($t - $script:lastMove -ge 50) { $script:lastMove = $t; Note 'move' '' '' } }
  $onDown = { Note 'click' 'down' '' }
  $onUp = { Note 'click' 'up' '' }
  function Watch($c) { $c.Add_MouseMove($onMove); $c.Add_MouseDown($onDown); $c.Add_MouseUp($onUp); foreach ($x in $c.Controls) { Watch $x } }
  Watch $f
  $f.Add_Activated({ Note 'front' 'down' '' })
  $f.Add_Deactivate({ Note 'front' 'up' '' })
}
$poll.Start()
$f.Add_Shown({ [IO.File]::WriteAllText($Ready, (@{ pid = $PID; hwnd = $f.Handle.ToInt64() } | ConvertTo-Json -Compress)) })
[System.Windows.Forms.Application]::Run($f)
