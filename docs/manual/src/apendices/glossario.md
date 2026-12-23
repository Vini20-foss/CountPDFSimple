# Glossário

**ABI do Landlock.** Versão do conjunto de recursos do Landlock que o kernel oferece. Cada versão
acrescenta direitos que podem ser controlados; pedir um direito que a versão não conhece é recusado.

**allowlist.** Lista do que é permitido; tudo fora dela é negado. O filtro seccomp do renderizador
é uma allowlist de chamadas de sistema.

**descritor de arquivo (fd).** Número que um processo usa para se referir a um arquivo aberto. O
renderizador recebe o descritor do PDF, nunca o caminho, e por isso não precisa de acesso ao
diretório onde o arquivo está.

**falha fechada (fail closed).** Diante de um erro na proteção, o sistema recusa a operação em vez
de seguir sem a proteção.

**ladrilho (tile).** Pedaço de 512 × 512 pixels de uma página. Só os ladrilhos visíveis são
renderizados.

**Landlock.** Mecanismo do kernel Linux que permite a um processo restringir a si mesmo o acesso a
arquivos, à rede e a outros processos, sem privilégios de administrador.

**memfd selado.** Arquivo anônimo em memória (`memfd_create`) ao qual se aplicam selos que proíbem
encolher, crescer e escrever. Depois de selado, quem o criou não pode mais mudar o conteúdo.

**NoNewPrivs.** Atributo de processo que impede ganhar privilégios ao executar outro programa;
pré-requisito para instalar um filtro seccomp sem ser administrador.

**poppler.** Biblioteca livre de interpretação e renderização de PDF, usada pelo renderizador.

**`SCM_RIGHTS`.** Forma de enviar descritores de arquivo de um processo a outro por um socket Unix.

**seccomp.** Mecanismo do kernel Linux que filtra as chamadas de sistema de um processo. Chamadas
proibidas podem retornar erro ou matar o processo.

**sonda de fuga.** Teste em que o próprio renderizador, já confinado, tenta uma ação proibida; o
teste passa se a ação falhar.

**`SIGSYS`.** Sinal com que o kernel mata um processo que fez uma chamada de sistema proibida pelo
filtro seccomp.
