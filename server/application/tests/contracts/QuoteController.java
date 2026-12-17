package test;
@RestController
public class QuoteController implements QuoteApi {
    private QuoteService quotes;
    @PostMapping("/quotes")
    public void update() { quotes.save(); }
}
