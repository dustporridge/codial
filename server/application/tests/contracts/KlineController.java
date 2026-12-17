package test;
@RestController
public class KlineController {
    private KlineService service;
    @GetMapping("/list")
    public void list(String symbol) { service.list(symbol); }
}
