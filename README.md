# Gerenciador Leve

Gerenciador de tarefas do Windows feito em Rust, pequeno e rápido: lista de processos com CPU, memória, disco
e GPU de cada um, cartões de desempenho com histórico (CPU, memória, GPU, disco e rede) e encerrar processo com
confirmação. Em português e inglês.

Medido num Core Ultra 9 com RTX 5070, atualizando a cada 1 s: cerca de 0,12% da CPU. O `.exe` tem 5,5 MB.

## Como usar

1. Compile com `cargo build --release` (precisa do Rust e do MSVC) e abra
   `target\release\gerenciador-leve.exe`.
2. A tabela mostra os processos agrupados por nome. Clique no título de uma coluna para ordenar.
3. **Ctrl+F** busca por nome, PID ou caminho. **Delete** encerra o processo selecionado, sempre com confirmação.
   As setas navegam pela lista.
4. Botão direito numa linha: encerrar, encerrar árvore, prioridade, abrir local do arquivo, copiar caminho e PID.
5. **Configurações** muda idioma, tema, intervalo de atualização (0,5 a 5 s) e "sempre no topo".

Processos do sistema que derrubam o Windows se forem encerrados (csrss, lsass, winlogon e afins) são bloqueados.
Sem rodar como administrador, alguns processos não podem ser encerrados e a memória dos protegidos aparece vazia.

## Licença

MIT.
