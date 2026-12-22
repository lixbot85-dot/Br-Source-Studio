fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico"); // caminho do ícone, relativo à raiz do projeto
        res.compile().unwrap();
    }
}