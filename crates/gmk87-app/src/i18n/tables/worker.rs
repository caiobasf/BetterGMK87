//! Translations: worker.

pub const TABLE: &[(&str, &str, &str)] = &[
    // Operation names that only appear in messages (the others are in app.rs).
    ("Reading", "Leitura", "读取"),
    ("Setting the time", "Acerto da hora", "校准时间"),
    // Failure messages.
    ("{what} failed: {error}", "{what} falhou: {error}", "{what}失败：{error}"),
    ("{what}: {error}", "{what}: {error}", "{what}：{error}"),
    ("{what}: needs the project firmware v7 connected", "{what}: precisa do firmware do projeto v7 conectado", "{what}：需要连接项目固件 v7"),
    ("{what}: first make a backup that includes the clock artwork", "{what}: faça antes uma cópia de segurança com os desenhos do relógio", "{what}：请先做一份包含时钟图案的备份"),
    ("this version of the project firmware can only switch screens", "esta versão do firmware do projeto só troca de tela", "此版本的项目固件只能切换屏幕"),
    ("request not supported by the project firmware", "pedido sem suporte no firmware do projeto", "项目固件不支持此请求"),
    ("the backup needs the project firmware connected", "a cópia precisa do firmware do projeto conectado", "备份需要连接项目固件"),
    ("the flash data area differed between the two reads", "a área de dados da flash veio diferente nas duas leituras", "两次读取的闪存数据区内容不一致"),
    ("writing macros needs the project firmware v8", "gravar macros precisa do firmware do projeto v8", "写入宏需要项目固件 v8"),
    ("setting the time needs the project firmware v8 (or the factory firmware, over the cable)", "acertar a hora precisa do firmware do projeto v8 (ou do de fábrica, pelo cabo)", "校准时间需要项目固件 v8（或通过数据线使用出厂固件）"),
    ("the bank status needs the project firmware v8", "o estado dos bancos precisa do firmware do projeto v8", "读取固件分区状态需要项目固件 v8"),
    ("connect the keyboard running the project firmware", "conecte o teclado com o firmware do projeto", "请连接运行项目固件的键盘"),
    ("firmware can only be flashed over the USB cable", "gravar firmware só pelo cabo USB", "只能通过 USB 数据线刷写固件"),
    ("this project firmware cannot update itself; install v8 with the wizard (Settings > Firmware)", "este firmware do projeto não se atualiza sozinho; instale a v8 pelo assistente (Configurações > Firmware)", "此项目固件无法自行更新；请通过向导安装 v8（设置 > 固件）"),
    ("first make a backup that includes the factory firmware and the flash", "faça antes uma cópia de segurança com o firmware de fábrica e a flash", "请先做一份包含出厂固件和闪存的备份"),
    ("a version is being tested: confirm it or turn the keyboard off first", "há uma versão em teste: confirme ou desligue o teclado antes", "有一个版本正在测试：请先确认，或关闭键盘"),
    ("the keyboard says it is running {running}, not {expected}; nothing was written", "o teclado diz rodar {running}, não {expected}; nada foi gravado", "键盘显示运行的是 {running}，而不是 {expected}；未写入任何内容"),
    ("connect the keyboard with the USB cable, running the factory firmware", "ligue o teclado pelo cabo USB, com o firmware de fábrica", "请用 USB 数据线连接键盘，并使用出厂固件"),
    ("the V0111 erases the firmware stored in the other bank at power-on; it is not installed from here", "o V0111 apaga o firmware guardado no outro banco ao ligar; não é instalado por aqui", "V0111 在开机时会擦除另一个分区中保存的固件；不能在此安装"),
    ("it only flashes from the factory V0105 (the keyboard reports revision {revision}); nothing was written", "só grava a partir do V0105 de fábrica (o teclado mostra a revisão {revision}); nada foi gravado", "只能从出厂 V0105 开始刷写（键盘显示的版本是 {revision}）；未写入任何内容"),
    ("the keyboard is running {running}, not the known V0105; nothing was written", "o teclado roda {running}, não o V0105 conhecido; nada foi gravado", "键盘运行的是 {running}，不是已知的 V0105；未写入任何内容"),
    ("only over the cable, with the project firmware", "só pelo cabo, com o firmware do projeto", "只能通过数据线，并使用项目固件"),
    // Claude status and screen switching.
    ("{state} ({now}) — integration off", "{state} ({now}) — integração desligada", "{state} ({now}) — 集成已关闭"),
    ("{state} ({now}) — screen does not change", "{state} ({now}) — tela não muda", "{state} ({now}) — 屏幕不切换"),
    ("Keyboard not connected.", "Teclado não conectado.", "键盘未连接。"),
    ("No numbers from the Claude Code status line have arrived yet.", "Ainda não chegaram números da status line do Claude Code.", "尚未收到 Claude Code 状态栏的数据。"),
    ("Send the screens from this app once first: without the copy of the last upload, the others would be erased.", "Envie as telas por este app uma vez antes: sem a cópia do último envio, as outras seriam apagadas.", "请先用本应用发送一次屏幕：没有上次发送的副本，其他屏幕会被清除。"),
    ("There is no room for the status screen: leave 1 frame free in the screen list and send again.", "Não há espaço para a tela de status: deixe 1 quadro livre na lista de telas e envie de novo.", "状态屏幕没有空间：请在屏幕列表中留出 1 帧，然后重新发送。"),
    ("Sending status ({summary}), {frames} frames…", "Enviando status ({summary}), {frames} quadros…", "正在发送状态（{summary}），共 {frames} 帧…"),
    ("{state}: {screen}. Pick another screen in the list above.", "{state}: {screen}. Escolha outra tela na lista acima.", "{state}：{screen}。请在上方列表中选择其他屏幕。"),
    ("{state}: {screen} at {time}", "{state}: {screen} às {time}", "{state}：{screen}，{time}"),
    ("{state}: switching to {screen} failed ({error})", "{state}: troca para {screen} falhou ({error})", "{state}：切换到 {screen} 失败（{error}）"),

];
