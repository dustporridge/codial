package test;
@RestController
public class PayController {
    private PayService service;
    @PostMapping("/pay")
    public void pay() { service.pay(); }
}
