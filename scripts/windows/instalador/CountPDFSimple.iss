; Instalador do CountPDFSimple para Windows (Inno Setup 6).
;
; Gerado por scripts\windows\gerar-instalador.ps1, que monta a pasta do programa
; (montar-pacote.sh), compila este script e grava os hashes SHA-384 e SHA3-512.
;
; Decisões (docs/opencode/windows-plano.md, modelo de ameaça):
; - Instala por máquina em Program Files e não deixa escolher outra pasta: lá só
;   administradores escrevem, e o leitor avisa se a própria pasta for alterável.
; - Não muda permissão nenhuma: Program Files já dá leitura ao renderizador isolado
;   ("todos os pacotes de aplicativos restritos").
; - Atalhos no menu Iniciar e na área de trabalho e o item "Abrir com" para PDF são
;   opcionais, escolhidos pelo usuário.
; - O instalador não abre o leitor no fim: o usuário abre pelo atalho, sem privilégio.
; - Ao atualizar, apaga antes os arquivos da versão anterior: nenhuma DLL velha fica.

#ifndef Versao
  #define Versao "0.1.0"
#endif
#ifndef Pacote
  #define Pacote "..\..\..\target\pacote\CountPDFSimple"
#endif
#ifndef Saida
  #define Saida "..\..\..\target\pacote"
#endif
#define Raiz "..\..\.."

[Setup]
; Identidade fixa: a mesma em todas as versões, para atualizar no lugar.
AppId={{6F0B8E52-3C1D-4A7E-9B25-C0B7D1F4E8A3}
AppName=CountPDFSimple
AppVersion={#Versao}
AppVerName=CountPDFSimple {#Versao}
AppPublisher=Projeto CountPDFSimple
AppCopyright=GPL-3.0-or-later
VersionInfoVersion={#Versao}
VersionInfoDescription=Instalador do CountPDFSimple
VersionInfoProductName=CountPDFSimple
DefaultDirName={autopf}\CountPDFSimple
DisableDirPage=yes
DefaultGroupName=CountPDFSimple
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Windows 10 1809 ou mais novo (AppContainer menos privilegiado).
MinVersion=10.0.17763
LicenseFile={#Raiz}\LICENSE
SetupIconFile={#Raiz}\dados\windows\cps.ico
UninstallDisplayIcon={app}\bin\cps.exe
UninstallDisplayName=CountPDFSimple
WizardStyle=modern
Compression=lzma2/ultra64
SolidCompression=yes
LZMANumBlockThreads=4
OutputDir={#Saida}
OutputBaseFilename=CountPDFSimple-{#Versao}-instalador-x64
SetupLogging=yes
ChangesAssociations=yes
CloseApplications=yes
RestartApplications=no
; Idioma do Windows (interface do usuário); sem tradução, o primeiro de [Languages], inglês.
LanguageDetectionMethod=uilanguage
ShowLanguageDialog=no

[Languages]
; Inglês primeiro: é o que vale quando o Windows está num idioma sem tradução. Chinês simplificado
; e hindi não vêm com o Inno Setup (arquivos não oficiais): o instalador sai em inglês nesses
; sistemas, e o leitor, já instalado, fala o idioma deles.
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "ko"; MessagesFile: "compiler:Languages\Korean.isl"
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "ar"; MessagesFile: "compiler:Languages\Arabic.isl"

[CustomMessages]
ptbr.AtalhoMenu=Criar atalho no menu Iniciar
ptbr.AtalhoArea=Criar atalho na área de trabalho
ptbr.Atalhos=Atalhos:
ptbr.AbrirCom=Mostrar o CountPDFSimple em "Abrir com" para arquivos PDF
ptbr.Integracao=Integração com o Windows:
ptbr.Descricao=Leitor de PDF com o documento aberto num processo isolado
en.AtalhoMenu=Create a Start menu shortcut
en.AtalhoArea=Create a desktop shortcut
en.Atalhos=Shortcuts:
en.AbrirCom=Show CountPDFSimple in "Open with" for PDF files
en.Integracao=Windows integration:
en.Descricao=PDF reader that opens documents in an isolated process
es.AtalhoMenu=Crear un acceso directo en el menú Inicio
es.AtalhoArea=Crear un acceso directo en el escritorio
es.Atalhos=Accesos directos:
es.AbrirCom=Mostrar CountPDFSimple en "Abrir con" para archivos PDF
es.Integracao=Integración con Windows:
es.Descricao=Lector de PDF que abre los documentos en un proceso aislado
ru.AtalhoMenu=Создать ярлык в меню «Пуск»
ru.AtalhoArea=Создать ярлык на рабочем столе
ru.Atalhos=Ярлыки:
ru.AbrirCom=Показывать CountPDFSimple в списке «Открыть с помощью» для PDF-файлов
ru.Integracao=Интеграция с Windows:
ru.Descricao=Программа для чтения PDF, открывающая документы в изолированном процессе
ko.AtalhoMenu=시작 메뉴에 바로 가기 만들기
ko.AtalhoArea=바탕 화면에 바로 가기 만들기
ko.Atalhos=바로 가기:
ko.AbrirCom=PDF 파일의 "연결 프로그램"에 CountPDFSimple 표시
ko.Integracao=Windows 통합:
ko.Descricao=문서를 격리된 프로세스에서 여는 PDF 뷰어
ja.AtalhoMenu=スタートメニューにショートカットを作成する
ja.AtalhoArea=デスクトップにショートカットを作成する
ja.Atalhos=ショートカット:
ja.AbrirCom=PDF ファイルの「プログラムから開く」に CountPDFSimple を表示する
ja.Integracao=Windows との統合:
ja.Descricao=文書を隔離されたプロセスで開く PDF ビューアー
ar.AtalhoMenu=إنشاء اختصار في قائمة "ابدأ"
ar.AtalhoArea=إنشاء اختصار على سطح المكتب
ar.Atalhos=الاختصارات:
ar.AbrirCom=إظهار CountPDFSimple في "فتح باستخدام" لملفات PDF
ar.Integracao=التكامل مع Windows:
ar.Descricao=قارئ PDF يفتح المستندات في عملية معزولة

[Tasks]
Name: "menu"; Description: "{cm:AtalhoMenu}"; GroupDescription: "{cm:Atalhos}"
Name: "area"; Description: "{cm:AtalhoArea}"; GroupDescription: "{cm:Atalhos}"; Flags: unchecked
Name: "abrircom"; Description: "{cm:AbrirCom}"; GroupDescription: "{cm:Integracao}"

[InstallDelete]
; Só dentro da pasta do programa (fixa em Program Files: DisableDirPage).
Type: filesandordirs; Name: "{app}\bin"
Type: filesandordirs; Name: "{app}\lib"
Type: filesandordirs; Name: "{app}\share"
Type: filesandordirs; Name: "{app}\etc"

[Files]
Source: "{#Pacote}\*"; DestDir: "{app}"; Flags: recursesubdirs createallsubdirs ignoreversion

[Icons]
Name: "{autoprograms}\CountPDFSimple"; Filename: "{app}\bin\cps.exe"; IconFilename: "{app}\bin\cps.exe"; Comment: "{cm:Descricao}"; Tasks: menu
Name: "{autodesktop}\CountPDFSimple"; Filename: "{app}\bin\cps.exe"; IconFilename: "{app}\bin\cps.exe"; Comment: "{cm:Descricao}"; Tasks: area

[Registry]
; "Abrir com": registra o programa e o tipo, sem tomar o lugar do leitor padrão (no Windows 10 e
; 11 só o usuário escolhe o padrão, em Configurações).
Root: HKLM; Subkey: "Software\Classes\CountPDFSimple.PDF"; ValueType: string; ValueName: ""; ValueData: "Documento PDF"; Flags: uninsdeletekey; Tasks: abrircom
Root: HKLM; Subkey: "Software\Classes\CountPDFSimple.PDF\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\bin\cps.exe"",0"; Tasks: abrircom
Root: HKLM; Subkey: "Software\Classes\CountPDFSimple.PDF\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\bin\cps.exe"" ""%1"""; Tasks: abrircom
; ValueType: none só cria a chave, sem valor (EP-CPS-46): o valor é texto vazio, como o do Edge.
Root: HKLM; Subkey: "Software\Classes\.pdf\OpenWithProgids"; ValueType: string; ValueName: "CountPDFSimple.PDF"; ValueData: ""; Flags: uninsdeletevalue; Tasks: abrircom
Root: HKLM; Subkey: "Software\Classes\Applications\cps.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "CountPDFSimple"; Flags: uninsdeletekey; Tasks: abrircom
Root: HKLM; Subkey: "Software\Classes\Applications\cps.exe\SupportedTypes"; ValueType: string; ValueName: ".pdf"; ValueData: ""; Tasks: abrircom
Root: HKLM; Subkey: "Software\Classes\Applications\cps.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\bin\cps.exe"" ""%1"""; Tasks: abrircom
Root: HKLM; Subkey: "Software\CountPDFSimple\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "CountPDFSimple"; Flags: uninsdeletekey; Tasks: abrircom
Root: HKLM; Subkey: "Software\CountPDFSimple\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "{cm:Descricao}"; Tasks: abrircom
Root: HKLM; Subkey: "Software\CountPDFSimple\Capabilities"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: """{app}\bin\cps.exe"",0"; Tasks: abrircom
Root: HKLM; Subkey: "Software\CountPDFSimple\Capabilities\FileAssociations"; ValueType: string; ValueName: ".pdf"; ValueData: "CountPDFSimple.PDF"; Tasks: abrircom
Root: HKLM; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "CountPDFSimple"; ValueData: "Software\CountPDFSimple\Capabilities"; Flags: uninsdeletevalue; Tasks: abrircom

; Sem "abrir agora" no fim: se o instalador foi aberto a partir de uma janela elevada, o
; "usuário original" já é o administrador e o leitor abriria elevado (EP-CPS-47). O usuário abre
; pelo atalho, sem privilégio.
