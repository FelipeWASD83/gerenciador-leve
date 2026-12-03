# CLAUDE.md — gerenciador-leve

Gerenciador de tarefas do Windows em Rust, leve: lista de processos com CPU, memória, disco e GPU,
cartões de desempenho (CPU, memória, GPU, disco, rede) e encerrar processo com confirmação.
Criado em 02/12/2026 a pedido dele ("gerenciador de tarefas, porém bom e leve"; escolheu a versão de
processos do Windows, não a de afazeres). Versão **1.0.0**. Roda só no PC dele.

## Como rodar

- Atalho **Gerenciador Leve** no Menu Iniciar (aponta para `target\release\gerenciador-leve.exe`).
- Compilar: `cargo build --release` (primeira vez ~2 min, depois ~40 s). Rust stable, alvo MSVC.
- Sem testes automatizados ainda. A conferência foi manual: janela aberta, busca, seleção,
  painel de detalhes e encerrar uma calculadora de teste.

## Como é por dentro (resumo)

- `src/monitor.rs`: thread amostradora. Lê processos (sysinfo), rede, e os contadores PDH. Manda um
  `Snapshot` pelo canal e acorda a janela. Pausa sozinha com a janela minimizada.
- `src/gpu.rs`: **uma** consulta PDH com curinga (`\GPU Engine(*)`, `\GPU Process Memory(*)`,
  `\GPU Adapter Memory(*)`, `\PhysicalDisk(_Total)`), em vez de um contador por PID (o que o sysinfo
  faria com a feature `gpu` ligada por processo). GPU do processo = engine mais ocupada dele.
- `src/app.rs`: interface egui (eframe, backend OpenGL/glow). Tabela virtualizada, agrupar por nome,
  ordenar, menu de botão direito, Delete encerra, Ctrl+F busca, setas navegam.
- `src/winutil.rs`: encerrar (TerminateProcess), árvore, prioridade, checagem de administrador.
  `is_protected` **bloqueia** csrss, wininit, winlogon, smss, services, lsass, System e afins.
- `src/settings.rs`: `%APPDATA%\gerenciador-leve\settings.ini` (idioma, intervalo, tema, ordenação).
- `src/i18n.rs`: português e inglês (app novo nasce nos dois).

## Armadilhas

- Memória fica **0** (célula vazia) em processo protegido sem administrador (dwm, System): limite do
  sysinfo sem privilégio. Não é bug da tabela.
- O consumo medido (release, 1 s de atualização, janela aberta): ~0,12% da CPU total (~2,9% de um
  núcleo), ~100 MB de working set. **A maior parte da memória é o driver OpenGL da NVIDIA**
  (`nvgpucomp64.dll` + `nvoglv64.dll` ≈ 150 MB mapeados), não o código do app. Trocar para renderização por
  software (egui em CPU) derrubaria isso, mas é trabalho à parte.
- Janela OpenGL: o RTSS/Afterburner injeta o OSD dentro dela (aparece em print, não é do app).
- `Panel`, `Modal` e `Id::new` mudaram no egui 0.38: o `Id::new` está marcado como obsoleto e o
  `#[allow(deprecated)]` no diálogo é de propósito.
- Para tirar print de teste use `PrintWindow` (flag 2); `CopyFromScreen` pega o que estiver por cima.

## Falta (decisão dele)

- **Atualização dentro do app** pelas releases do GitHub (regra da raiz para todo app): não feita, e
  depende de criar o repositório (privado ou público, ele escolhe).
- Ícone dentro do `.exe` (hoje só o atalho e a janela têm o desenho).
- Reabrir como administrador por um botão.
