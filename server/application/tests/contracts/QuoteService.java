package test;
@Service
public class QuoteService {
    private QuoteStore store;
    public void save() { store.save(); }
}
